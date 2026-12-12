using System.Runtime.CompilerServices;
using global::SkiaSharp;
using global::SkiaSharp.HarfBuzz;
using netDxf.Shadow.Geometry;

namespace netDxf.Shadow.Rendering.SkiaSharp;

public readonly record struct SkiaTextCacheStatistics(long ShapeCompilations, long ShapeHits, int CachedRuns, int CachedUnits)
{
    public long LayoutCompilations { get; init; }
    public long SharedLayoutHits { get; init; }
    public int CachedLayouts { get; init; }
    public int CachedLayoutUnits { get; init; }
}

/// <summary>HarfBuzz shaping and native glyph bounds, detached into immutable layout results.
/// May be shared between a RenderCompiler and SkiaRenderBackend; the host owns its lifetime.</summary>
public sealed partial class SkiaTextLayoutEngine : ITextLayoutEngine, ITextOutlineProvider, IDisposable
{
    private sealed record FontEntry(SKTypeface Typeface, SKShaper Shaper) : IDisposable
    {
        public void Dispose() { Shaper.Dispose(); Typeface.Dispose(); }
    }
    private readonly object gate = new();
    private readonly Dictionary<(string Family, bool Bold, bool Italic), FontEntry> fonts = new();
    private ConditionalWeakTable<CadText, RichTextLayoutResult> layouts = new();
    private SKPaint? drawPaint = new() { IsAntialias = true, Style = SKPaintStyle.Fill };
    private long revision;
    private bool disposed;
    public long Revision => Interlocked.Read(ref revision);
    /// <summary>Cumulative shaping/layout work and bounded shared-cache occupancy.
    /// SharedLayoutHits excludes the existing per-CadText identity fast path.</summary>
    public SkiaTextCacheStatistics CacheStatistics
    {
        get
        {
            lock (gate) return new(shapeCompilations, shapeHits, shapedRuns.Count, shapedUnits)
            {
                LayoutCompilations = layoutCompilations, SharedLayoutHits = sharedLayoutHits,
                CachedLayouts = sharedLayouts.Count, CachedLayoutUnits = layoutUnits
            };
        }
    }

    public RichTextLayoutResult Layout(CadText text)
    {
        ArgumentNullException.ThrowIfNull(text);
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            return layouts.GetValue(text, LayoutShared);
        }
    }

    public void InvalidateFonts()
    {
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            ClearShapedRuns();
            foreach (var font in fonts.Values) font.Dispose();
            fonts.Clear(); layouts = new(); ClearSharedLayouts(); Interlocked.Increment(ref revision);
        }
    }

    private TextRunMetrics Measure(RichTextStyle style, string content)
    {
        using var shaped = GetShapedRun(style, content);
        return shaped.Value.Metrics;
    }

    internal void Draw(SKCanvas canvas, CadText text, RichTextLayoutResult layout, Viewport viewport, uint color, bool selected)
    {
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            var origin = viewport.ToScreen(text.Origin); var scale = viewport.PixelsPerUnit;
            var matrix = new SKMatrix
            {
                ScaleX = F(text.XAxis.X * scale), SkewY = F(-text.XAxis.Y * scale),
                SkewX = F(-text.YAxis.X * scale), ScaleY = F(text.YAxis.Y * scale),
                TransX = F(origin.X), TransY = F(origin.Y), Persp2 = 1
            };
            var paint = drawPaint ?? new SKPaint { IsAntialias = true, Style = SKPaintStyle.Fill };
            drawPaint = null;
            canvas.Save();
            try
            {
                paint.Style = SKPaintStyle.Fill;
                canvas.Concat(in matrix);
                foreach (var run in layout.Runs)
                {
                    using var shaped = GetShapedRun(run.Style, run.Text);
                    if (shaped.Value.Blob is not { } blob) continue;
                    paint.Color = new SKColor(Resolve(run.Style.Color));
                    if (run.Style.WidthFactor == 1.0 && run.Style.ObliqueDegrees == 0.0)
                    {
                        canvas.DrawText(blob, F(run.X), F(run.Y), paint);
                    }
                    else
                    {
                        var local = new SKMatrix
                        {
                            ScaleX = F(run.Style.WidthFactor), SkewX = F(-Math.Tan(run.Style.ObliqueDegrees * Math.PI / 180)), ScaleY = 1,
                            TransX = F(run.X), TransY = F(run.Y), Persp2 = 1
                        };
                        canvas.Save();
                        try
                        {
                            canvas.Concat(in local);
                            canvas.DrawText(blob, 0, 0, paint);
                        }
                        finally { canvas.Restore(); }
                    }
                }
                if (!layout.Rules.IsDefaultOrEmpty)
                {
                    paint.Style = SKPaintStyle.Stroke;
                    foreach (var rule in layout.Rules)
                    {
                        paint.Color = new SKColor(Resolve(rule.Color)); paint.StrokeWidth = F(rule.Thickness);
                        canvas.DrawLine(F(rule.X1), F(rule.Y1), F(rule.X2), F(rule.Y2), paint);
                    }
                }
            }
            finally
            {
                canvas.Restore();
                if (drawPaint is null && !disposed) drawPaint = paint;
                else paint.Dispose();
            }
            uint Resolve(uint? authored) => selected || authored is null ? color :
                (authored.Value & 0xffffffu) | ((authored.Value >> 24) * (color >> 24) / 255) << 24;
        }
    }

    private FontEntry GetFont(RichTextStyle style)
    {
        var key = (style.FontFamily, style.Bold, style.Italic);
        if (fonts.TryGetValue(key, out var entry)) return entry;
        if (fonts.Count >= 64) { ClearSharedLayouts(); ClearShapedRuns(); foreach (var old in fonts.Values) old.Dispose(); fonts.Clear(); }
        using var nativeStyle = new SKFontStyle(style.Bold ? SKFontStyleWeight.Bold : SKFontStyleWeight.Normal,
            SKFontStyleWidth.Normal, style.Italic ? SKFontStyleSlant.Italic : SKFontStyleSlant.Upright);
        var family = style.FontFamily;
        if (family.EndsWith(".ttf", StringComparison.OrdinalIgnoreCase) || family.EndsWith(".otf", StringComparison.OrdinalIgnoreCase))
            family = Path.GetFileNameWithoutExtension(family);
        var typeface = typefaceResolver?.Invoke(style) ?? SKTypeface.FromFamilyName(family, nativeStyle) ?? SKTypeface.FromFamilyName("sans-serif", nativeStyle)
            ?? throw new InvalidOperationException("No usable system font is installed.");
        entry = new(typeface, new SKShaper(typeface)); fonts[key] = entry; return entry;
    }
    private static float F(double value)
    {
        if (!double.IsFinite(value) || Math.Abs(value) > float.MaxValue) throw new ArithmeticException("Text coordinate exceeds the native backend range.");
        return (float)value;
    }
    public void Dispose()
    {
        lock (gate)
        {
            if (disposed) return;
            disposed = true; ClearShapedRuns(); foreach (var entry in fonts.Values) entry.Dispose(); fonts.Clear(); layouts = new(); ClearSharedLayouts();
            drawPaint?.Dispose(); drawPaint = null;
        }
    }
}
