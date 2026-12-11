using System.Buffers;
using global::SkiaSharp;

namespace netDxf.Shadow.Rendering.SkiaSharp;

public sealed partial class SkiaTextLayoutEngine
{
    private const int MaximumShapedRuns = 4096;
    private const int MaximumShapedUnits = 262_144;
    private readonly record struct ShapeKey(FontEntry Font, float Height, string Content);
    private sealed record ShapedRun(ShapeKey Key, TextRunMetrics Metrics, SKTextBlob? Blob, int Units) : IDisposable
    {
        public void Dispose() => Blob?.Dispose();
    }
    private readonly struct ShapedRunLease(ShapedRun value, bool owned) : IDisposable
    {
        internal ShapedRun Value => value;
        public void Dispose() { if (owned) value.Dispose(); }
    }
    private readonly Dictionary<ShapeKey, LinkedListNode<ShapedRun>> shapedRuns = new();
    private readonly LinkedList<ShapedRun> shapeOrder = new();
    private int shapedUnits;
    private long shapeCompilations, shapeHits;

    // All callers hold gate. Color, layout position, width, shear and camera transforms
    // remain draw-time state; the native font and exact string determine glyph shaping.
    private ShapedRunLease GetShapedRun(RichTextStyle style, string content)
    {
        var key = new ShapeKey(GetFont(style), F(style.Height), content);
        if (shapedRuns.TryGetValue(key, out var node))
        {
            shapeOrder.Remove(node); shapeOrder.AddLast(node); shapeHits++;
            return new(node.Value, false);
        }
        using var font = new SKFont(key.Font.Typeface, key.Height)
        { LinearMetrics = true, Subpixel = true, Hinting = SKFontHinting.None, Edging = SKFontEdging.Antialias };
        var shape = key.Font.Shaper.Shape(content, font);
        var glyphCount = shape.Codepoints.Length;
        ushort[]? rentedGlyphs = glyphCount > 128 ? ArrayPool<ushort>.Shared.Rent(glyphCount) : null;
        SKRect[]? rentedRects = glyphCount > 128 ? ArrayPool<SKRect>.Shared.Rent(glyphCount) : null;
        Span<ushort> smallGlyphs = glyphCount <= 128 ? stackalloc ushort[glyphCount] : Span<ushort>.Empty;
        Span<SKRect> smallRects = glyphCount <= 128 ? stackalloc SKRect[glyphCount] : Span<SKRect>.Empty;
        Span<ushort> glyphs = rentedGlyphs is not null ? rentedGlyphs.AsSpan(0, glyphCount) : smallGlyphs;
        Span<SKRect> rectangles = rentedRects is not null ? rentedRects.AsSpan(0, glyphCount) : smallRects;
        var bounds = Bounds2.Empty;
        SKTextBlob? blob = null;
        var metrics = font.Metrics;
        try
        {
            for (var i = 0; i < glyphCount; i++) glyphs[i] = checked((ushort)shape.Codepoints[i]);
            font.GetGlyphWidths(glyphs, Span<float>.Empty, rectangles);
            for (var i = 0; i < glyphCount; i++)
            {
                var r = rectangles[i]; var p = shape.Points[i];
                if (!r.IsEmpty) bounds = bounds.Include(new(r.Left + p.X, r.Top + p.Y)).Include(new(r.Right + p.X, r.Bottom + p.Y));
            }
            if (glyphCount > 0)
            {
                using var builder = new SKTextBlobBuilder();
                var run = builder.AllocateRawPositionedRun(font, glyphCount, null);
                glyphs.CopyTo(run.Glyphs);
                shape.Points.AsSpan().CopyTo(run.Positions);
                blob = builder.Build();
            }
        }
        finally
        {
            if (rentedGlyphs is not null) ArrayPool<ushort>.Shared.Return(rentedGlyphs);
            if (rentedRects is not null) ArrayPool<SKRect>.Shared.Return(rentedRects);
        }
        var result = new ShapedRun(key,
            new(Math.Max(0, shape.Width), Math.Max(0, -metrics.Ascent), Math.Max(0, metrics.Descent), bounds),
            blob, Math.Max(content.Length, glyphCount));
        shapeCompilations++;
        // A single unusually long run is still rendered in full, with temporary ownership.
        if (result.Units > MaximumShapedUnits) return new(result, true);
        while (shapedRuns.Count >= MaximumShapedRuns || shapedUnits > MaximumShapedUnits - result.Units)
        {
            var oldest = shapeOrder.First!;
            shapeOrder.RemoveFirst(); shapedRuns.Remove(oldest.Value.Key);
            shapedUnits -= oldest.Value.Units; oldest.Value.Dispose();
        }
        shapedRuns.Add(key, shapeOrder.AddLast(result)); shapedUnits += result.Units;
        return new(result, false);
    }

    private void ClearShapedRuns()
    {
        foreach (var run in shapeOrder) run.Dispose();
        shapedRuns.Clear(); shapeOrder.Clear(); shapedUnits = 0;
    }
}
