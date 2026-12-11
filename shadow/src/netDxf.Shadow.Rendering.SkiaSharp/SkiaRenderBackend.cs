using System.Runtime.InteropServices;
using global::SkiaSharp;
using netDxf.Shadow.Geometry;

namespace netDxf.Shadow.Rendering.SkiaSharp;

/// <summary>Returns borrowed images. The host controls trust, synchronization and resource lifetime.</summary>
public interface ISkiaImageResolver { SKImage? Resolve(string reference); }
/// <summary>Changing an image without changing its DXF reference must advance Revision.</summary>
public interface IVersionedSkiaImageResolver : ISkiaImageResolver { long Revision { get; } }

/// <summary>PNG output and direct rendering to caller-owned CPU/GPU canvases.</summary>
public sealed partial class SkiaRenderBackend : IRasterRenderBackend
{
    private readonly object gate = new();
    private readonly Dictionary<(RenderScene, Viewport, long ImageRevision, long FontRevision, uint Background), SKPicture> pictures = new();
    private readonly Dictionary<(RenderScene, double PixelsPerUnit, long ImageRevision, long FontRevision, uint Background), (SKPicture Picture, Vec3 Origin)> panPictures = new();
    private readonly Dictionary<(RenderClip, Viewport), SKPath> clipPaths = new();
    private readonly Dictionary<(double Brightness, double Contrast, double Fade, uint Background), SKColorFilter> imageFilters = new();
    private readonly List<int> visibleIndices = new();
    private SKPaint? itemPaint = CreateItemPaint();
    private SKPaint? imagePaint = CreateImagePaint();
    private SKPath? scratchPath = new();
    private SKPath? batchPath = new();
    private SKSurface? cachedSurface;
    private int cachedSurfaceWidth, cachedSurfaceHeight;
    private static SKPaint CreateItemPaint() => new()
    {
        IsAntialias = true, Style = SKPaintStyle.Stroke,
        StrokeCap = SKStrokeCap.Round, StrokeJoin = SKStrokeJoin.Round
    };
    private static SKPaint CreateImagePaint() => new() { IsAntialias = true };
    private readonly ISkiaImageResolver? images;
    private readonly SkiaTextLayoutEngine textEngine;
    private readonly bool ownsTextEngine;
    private bool disposed;
    public string Id => "skia";
    public SkiaRenderBackend(ISkiaImageResolver? images = null, SkiaTextLayoutEngine? textLayout = null)
    {
        this.images = images; textEngine = textLayout ?? new(); ownsTextEngine = textLayout is null;
    }

    private SKSurface GetOrCreateSurface(int width, int height)
    {
        if (cachedSurface is not null && cachedSurfaceWidth == width && cachedSurfaceHeight == height)
            return cachedSurface;
        cachedSurface?.Dispose();
        cachedSurface = SKSurface.Create(new SKImageInfo(width, height, SKColorType.Rgba8888, SKAlphaType.Premul))
            ?? throw new InvalidOperationException("Skia could not allocate the render surface.");
        cachedSurfaceWidth = width;
        cachedSurfaceHeight = height;
        return cachedSurface;
    }

    public RenderImage Render(RenderFrame frame, CancellationToken cancellationToken = default)
    {
        frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            var surface = GetOrCreateSurface(frame.Viewport.Width, frame.Viewport.Height);
            Draw(surface.Canvas, frame, cancellationToken);
            using var image = surface.Snapshot(); using var encoded = image.Encode(SKEncodedImageFormat.Png, 100);
            return new(encoded.ToArray(), "image/png");
        }
    }

    public RenderImage RenderPixels(RenderFrame frame, CancellationToken cancellationToken = default)
    {
        frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            var surface = GetOrCreateSurface(frame.Viewport.Width, frame.Viewport.Height);
            Draw(surface.Canvas, frame, cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
            var info = new SKImageInfo(frame.Viewport.Width, frame.Viewport.Height, SKColorType.Rgba8888, SKAlphaType.Unpremul);
            var bytes = GC.AllocateUninitializedArray<byte>(checked(info.Width * info.Height * 4));
            var pinned = GCHandle.Alloc(bytes, GCHandleType.Pinned);
            try
            {
                if (!surface.ReadPixels(info, pinned.AddrOfPinnedObject(), checked(info.Width * 4), 0, 0))
                    throw new InvalidOperationException("Skia could not read the render pixels.");
            }
            finally { pinned.Free(); }
            return new(bytes, "application/x-shadow-rgba");
        }
    }

    public void Draw(SKCanvas canvas, RenderFrame frame, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(canvas); frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this); cancellationToken.ThrowIfCancellationRequested();
            var hasSelection = frame.Selection is { Count: > 0 };
            var filledIndices = false;
            canvas.Save();
            try
            {
                canvas.ClipRect(new SKRect(0, 0, frame.Viewport.Width, frame.Viewport.Height)); canvas.Clear(new SKColor(frame.Background));
                if (images is not null && images is not IVersionedSkiaImageResolver)
                {
                    EnsureVisibleIndices();
                    DrawVisibleItemsBatched(canvas, frame, cancellationToken);
                }
                else if (CanUsePanInvariantPicture(frame.Scene, frame.Viewport))
                {
                    var imgRev = (images as IVersionedSkiaImageResolver)?.Revision ?? 0;
                    var pKey = (frame.Scene, frame.Viewport.PixelsPerUnit, imgRev, textEngine.Revision, frame.Background);
                    if (!panPictures.TryGetValue(pKey, out var cached))
                    {
                        var origin = frame.Scene.Bounds.Center;
                        var scale = frame.Viewport.PixelsPerUnit;
                        var halfW = frame.Scene.Bounds.Width * scale * 0.5 + 1024;
                        var halfH = frame.Scene.Bounds.Height * scale * 0.5 + 1024;
                        var recordViewport = new Viewport(origin, scale, 0, 0);
                        var recordFrame = frame with { Viewport = recordViewport, Selection = null };
                        using var recorder = new SKPictureRecorder();
                        var recording = recorder.BeginRecording(new SKRect(F(-halfW), F(-halfH), F(halfW), F(halfH)));
                        DrawAllItemsBatched(recording, recordFrame, cancellationToken);
                        var pic = recorder.EndRecording();
                        if (panPictures.Count >= 4) { foreach (var old in panPictures.Values) old.Picture.Dispose(); panPictures.Clear(); }
                        cached = (pic, origin);
                        panPictures[pKey] = cached;
                    }
                    var dx = (cached.Origin.X - frame.Viewport.Center.X) * frame.Viewport.PixelsPerUnit + frame.Viewport.Width / 2.0;
                    var dy = (frame.Viewport.Center.Y - cached.Origin.Y) * frame.Viewport.PixelsPerUnit + frame.Viewport.Height / 2.0;
                    canvas.Save();
                    try
                    {
                        canvas.Translate(F(dx), F(dy));
                        canvas.DrawPicture(cached.Picture);
                    }
                    finally { canvas.Restore(); }
                }
                else
                {
                    var key = (frame.Scene, frame.Viewport, (images as IVersionedSkiaImageResolver)?.Revision ?? 0, textEngine.Revision, frame.Background);
                    if (!pictures.TryGetValue(key, out var picture))
                    {
                        EnsureVisibleIndices();
                        using var recorder = new SKPictureRecorder();
                        var recording = recorder.BeginRecording(new SKRect(0, 0, frame.Viewport.Width, frame.Viewport.Height));
                        DrawVisibleItemsBatched(recording, frame, cancellationToken);
                        picture = recorder.EndRecording();
                        if (pictures.Count >= 4) { foreach (var old in pictures.Values) old.Dispose(); pictures.Clear(); }
                        pictures[key] = picture;
                    }
                    canvas.DrawPicture(picture);
                }
                if (hasSelection)
                {
                    EnsureVisibleIndices();
                    var items = frame.Scene.Items;
                    var selection = frame.Selection!;
                    foreach (var idx in visibleIndices)
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        var item = items[idx];
                        if (item.Style.Visible && selection.Contains(item.Key))
                            DrawItem(canvas, item, frame, frame.SelectionColor, true);
                    }
                }
            }
            finally { canvas.Restore(); }

            void EnsureVisibleIndices()
            {
                if (filledIndices) return;
                frame.FillVisibleItemIndices(visibleIndices);
                filledIndices = true;
            }
        }
    }

    private static bool CanUsePanInvariantPicture(RenderScene scene, Viewport viewport)
    {
        if (scene.Bounds.IsEmpty || scene.Items.Length > 20_000) return false;
        var sw = scene.Bounds.Width * viewport.PixelsPerUnit;
        var sh = scene.Bounds.Height * viewport.PixelsPerUnit;
        return double.IsFinite(sw) && double.IsFinite(sh) && sw <= 1_000_000 && sh <= 1_000_000;
    }

    private static float F(double value)
    {
        if (!double.IsFinite(value) || Math.Abs(value) > float.MaxValue) throw new ArithmeticException("Geometry exceeds the backend coordinate range.");
        return (float)value;
    }
    public void Dispose()
    {
        lock (gate)
        {
            if (disposed) return;
            disposed = true;
            foreach (var picture in pictures.Values) picture.Dispose(); pictures.Clear();
            foreach (var entry in panPictures.Values) entry.Picture.Dispose(); panPictures.Clear();
            foreach (var path in clipPaths.Values) path.Dispose(); clipPaths.Clear();
            foreach (var filter in imageFilters.Values) filter.Dispose(); imageFilters.Clear();
            cachedSurface?.Dispose(); cachedSurface = null;
            scratchPath?.Dispose(); scratchPath = null;
            batchPath?.Dispose(); batchPath = null;
            itemPaint?.Dispose(); itemPaint = null;
            imagePaint?.Dispose(); imagePaint = null;
            if (ownsTextEngine) textEngine.Dispose();
        }
    }
}
