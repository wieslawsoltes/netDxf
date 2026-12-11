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
    private readonly Dictionary<(RenderClip, Viewport), SKPath> clipPaths = new();
    private readonly Dictionary<(double Brightness, double Contrast, double Fade, uint Background), SKColorFilter> imageFilters = new();
    private readonly Dictionary<(CadGradient Gradient, Viewport Viewport, byte Alpha), SKShader> gradientShaders = new();
    private List<int>? pooledVisibleIndices = new();
    private SKPaint? itemPaint = CreateItemPaint();
    private SKPaint? imagePaint = CreateImagePaint();
    private SKPath? scratchPath = new();
    private SKPath? batchPath = new();
    private RetainedWorldScene? retainedWorldScene;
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

    private SKSurface LeaseSurface(int width, int height)
    {
        var surface = cachedSurface;
        cachedSurface = null;
        if (surface is not null && cachedSurfaceWidth == width && cachedSurfaceHeight == height)
            return surface;
        surface?.Dispose();
        return SKSurface.Create(new SKImageInfo(width, height, SKColorType.Rgba8888, SKAlphaType.Premul))
            ?? throw new InvalidOperationException("Skia could not allocate the render surface.");
    }

    private void ReturnSurface(SKSurface surface, int width, int height)
    {
        if (cachedSurface is null && !disposed)
        {
            cachedSurface = surface;
            cachedSurfaceWidth = width;
            cachedSurfaceHeight = height;
        }
        else
        {
            surface.Dispose();
        }
    }

    public RenderImage Render(RenderFrame frame, CancellationToken cancellationToken = default)
    {
        frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            var w = frame.Viewport.Width;
            var h = frame.Viewport.Height;
            var surface = LeaseSurface(w, h);
            try
            {
                Draw(surface.Canvas, frame, cancellationToken);
                using var image = surface.Snapshot(); using var encoded = image.Encode(SKEncodedImageFormat.Png, 100);
                return new(encoded.ToArray(), "image/png");
            }
            finally { ReturnSurface(surface, w, h); }
        }
    }

    public RenderImage RenderPixels(RenderFrame frame, CancellationToken cancellationToken = default)
    {
        frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            var w = frame.Viewport.Width;
            var h = frame.Viewport.Height;
            var surface = LeaseSurface(w, h);
            try
            {
                Draw(surface.Canvas, frame, cancellationToken);
                cancellationToken.ThrowIfCancellationRequested();
                var info = new SKImageInfo(w, h, SKColorType.Rgba8888, SKAlphaType.Unpremul);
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
            finally { ReturnSurface(surface, w, h); }
        }
    }

    public void Draw(SKCanvas canvas, RenderFrame frame, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(canvas); frame.Viewport.Validate();
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this); cancellationToken.ThrowIfCancellationRequested();
            var hasSelection = frame.Selection is { Count: > 0 };
            var indices = pooledVisibleIndices ?? new List<int>();
            pooledVisibleIndices = null;
            var filledIndices = false;
            canvas.Save();
            try
            {
                canvas.ClipRect(new SKRect(0, 0, frame.Viewport.Width, frame.Viewport.Height)); canvas.Clear(new SKColor(frame.Background));
                if (images is not null && images is not IVersionedSkiaImageResolver)
                {
                    EnsureVisibleIndices();
                    DrawVisibleItemsBatched(canvas, frame, indices, cancellationToken);
                }
                else
                {
                    var key = (frame.Scene, frame.Viewport, (images as IVersionedSkiaImageResolver)?.Revision ?? 0, textEngine.Revision, frame.Background);
                    if (!pictures.TryGetValue(key, out var picture))
                    {
                        EnsureVisibleIndices();
                        using var recorder = new SKPictureRecorder();
                        var recording = recorder.BeginRecording(new SKRect(0, 0, frame.Viewport.Width, frame.Viewport.Height));
                        DrawVisibleItemsBatched(recording, frame, indices, cancellationToken);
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
                    foreach (var idx in indices)
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        var item = items[idx];
                        if (item.Style.Visible && selection.Contains(item.Key))
                            DrawItem(canvas, item, frame, frame.SelectionColor, true);
                    }
                }
            }
            finally
            {
                canvas.Restore();
                indices.Clear();
                if (pooledVisibleIndices is null && !disposed) pooledVisibleIndices = indices;
            }

            void EnsureVisibleIndices()
            {
                if (filledIndices) return;
                frame.FillVisibleItemIndices(indices);
                filledIndices = true;
            }
        }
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
            foreach (var path in clipPaths.Values) path.Dispose(); clipPaths.Clear();
            foreach (var filter in imageFilters.Values) filter.Dispose(); imageFilters.Clear();
            foreach (var shader in gradientShaders.Values) shader.Dispose(); gradientShaders.Clear();
            cachedSurface?.Dispose(); cachedSurface = null;
            retainedWorldScene?.Dispose(); retainedWorldScene = null;
            scratchPath?.Dispose(); scratchPath = null;
            batchPath?.Dispose(); batchPath = null;
            itemPaint?.Dispose(); itemPaint = null;
            imagePaint?.Dispose(); imagePaint = null;
            pooledVisibleIndices = null;
            if (ownsTextEngine) textEngine.Dispose();
        }
    }
}
