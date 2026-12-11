using System.Buffers;
using System.Collections.Immutable;
using global::SkiaSharp;
using netDxf.Shadow.Geometry;

namespace netDxf.Shadow.Rendering.SkiaSharp;

public sealed partial class SkiaRenderBackend
{
    private void ApplyClip(SKCanvas canvas, RenderClip clip, Viewport viewport)
    {
        var key = (clip, viewport);
        if (!clipPaths.TryGetValue(key, out var path))
        {
            path = BuildOwnedPath(clip.Contours, viewport, CadFillRule.EvenOdd);
            if (clipPaths.Count >= 32) { foreach (var old in clipPaths.Values) old.Dispose(); clipPaths.Clear(); }
            clipPaths[key] = path;
        }
        canvas.ClipPath(path, SKClipOperation.Intersect, true);
    }

    private static bool IsBatchableSimpleStroke(RenderItem item) =>
        item.Clips.IsDefaultOrEmpty
        && item.Regions.IsDefaultOrEmpty
        && !item.Filled
        && item.Strokes.IsDefaultOrEmpty
        && item.Image is null
        && item.Text is null
        && item.Style.Dashes.IsDefaultOrEmpty
        && !item.Contours.IsDefaultOrEmpty;

    private void DrawVisibleItemsBatched(SKCanvas target, RenderFrame frame, CancellationToken cancellationToken)
    {
        var items = frame.Scene.Items;
        DrawSequenceBatched(target, frame, visibleIndices.Count, i => items[visibleIndices[i]], cancellationToken);
    }

    private void DrawAllItemsBatched(SKCanvas target, RenderFrame frame, CancellationToken cancellationToken)
    {
        var items = frame.Scene.Items;
        DrawSequenceBatched(target, frame, items.Length, i => items[i], cancellationToken);
    }

    private void DrawSequenceBatched(SKCanvas target, RenderFrame frame, int count, Func<int, RenderItem> getItem, CancellationToken cancellationToken)
    {
        var batch = batchPath ?? new SKPath(); batchPath = null;
        var paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
        var hasBatch = false;
        uint batchColor = 0;
        float batchWidth = 0;
        try
        {
            batch.Rewind();
            batch.FillType = SKPathFillType.EvenOdd;
            for (var i = 0; i < count; i++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                var item = getItem(i);
                if (!item.Style.Visible) continue;
                if (IsBatchableSimpleStroke(item))
                {
                    var color = item.Style.Argb;
                    var width = (float)Math.Max(1, item.Style.Lineweight * 96 / 25.4);
                    var hasDots = false;
                    foreach (var c in item.Contours)
                    {
                        if (c.Points.Length == 2 && c.Points[0] == c.Points[1]) { hasDots = true; break; }
                    }
                    if (!hasDots)
                    {
                        if (hasBatch && (color != batchColor || Math.Abs(width - batchWidth) > 1e-4f))
                        {
                            FlushBatch();
                        }
                        if (!hasBatch)
                        {
                            batch.Rewind();
                            batchColor = color;
                            batchWidth = width;
                            hasBatch = true;
                        }
                        AppendContours(batch, item.Contours, frame.Viewport);
                        continue;
                    }
                }
                if (hasBatch) FlushBatch();
                // Restore paint temporarily if DrawItem needs to re-lease it cleanly
                if (itemPaint is null) { itemPaint = paint; paint = null!; }
                DrawItem(target, item, frame, item.Style.Argb, false);
                paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
            }
            if (hasBatch) FlushBatch();
        }
        finally
        {
            if (batchPath is null && !disposed) batchPath = batch;
            else batch.Dispose();
            if (paint is not null)
            {
                if (itemPaint is null && !disposed) itemPaint = paint;
                else paint.Dispose();
            }
        }

        void FlushBatch()
        {
            paint.Color = new SKColor(batchColor);
            paint.Style = SKPaintStyle.Stroke;
            paint.Shader = null;
            paint.StrokeWidth = batchWidth;
            target.DrawPath(batch, paint);
            batch.Rewind();
            hasBatch = false;
        }
    }

    private void DrawItem(SKCanvas canvas, RenderItem item, RenderFrame frame, uint color, bool selected)
    {
        if (item.Clips.IsDefaultOrEmpty) { DrawItemContent(canvas, item, frame, color, selected); return; }
        canvas.Save();
        try
        {
            foreach (var clip in item.Clips) ApplyClip(canvas, clip, frame.Viewport);
            DrawItemContent(canvas, item, frame, color, selected);
        }
        finally { canvas.Restore(); }
    }

    private void DrawItemContent(SKCanvas canvas, RenderItem item, RenderFrame frame, uint color, bool selected)
    {
        // Keep one idle native paint and scratch path. Leasing preserves state on re-entry.
        var paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
        var path = scratchPath ?? new SKPath(); scratchPath = null;
        try
        {
            paint.Color = new SKColor(color); paint.Style = SKPaintStyle.Stroke; paint.Shader = null;
            paint.StrokeWidth = (float)Math.Max(1, item.Style.Lineweight * 96 / 25.4);
            DrawRegions(canvas, item, frame, paint, path, selected);
            if (item.Filled && !item.Contours.IsDefaultOrEmpty)
            {
                FillPath(path, item.Contours, frame.Viewport, CadFillRule.EvenOdd);
                paint.Style = SKPaintStyle.Fill; canvas.DrawPath(path, paint); paint.Style = SKPaintStyle.Stroke;
            }
            foreach (var group in item.Strokes)
            {
                if (group.Contours.IsDefaultOrEmpty) continue;
                FillPath(path, group.Contours, frame.Viewport, CadFillRule.EvenOdd);
                paint.Color = new SKColor(selected ? color : RenderPaint.Resolve(group.Argb, color));
                canvas.DrawPath(path, paint);
            }
            paint.Color = new SKColor(color);
            var contours = StrokePattern.GetContours(item);
            if (!contours.IsDefaultOrEmpty)
            {
                FillPath(path, contours, frame.Viewport, CadFillRule.EvenOdd);
                canvas.DrawPath(path, paint);
                foreach (var contour in contours)
                {
                    if (contour.Points.Length == 2 && contour.Points[0] == contour.Points[1])
                    {
                        var point = frame.Viewport.ToScreen(contour.Points[0]); paint.Style = SKPaintStyle.Fill;
                        canvas.DrawCircle(F(point.X), F(point.Y), Math.Max(0.5f, paint.StrokeWidth / 2), paint); paint.Style = SKPaintStyle.Stroke;
                    }
                }
            }
            if (item.Image is { Visible: true } reference)
            {
                canvas.Save();
                try { if (item.ImageClip is { } clip) ApplyClip(canvas, clip, frame.Viewport); DrawImage(canvas, reference, frame, paint, path, selected); }
                finally { canvas.Restore(); }
            }
            if (item.Text is { Height: > 0 } text)
            {
                canvas.Save();
                try { if (item.TextClip is { } clip) ApplyClip(canvas, clip, frame.Viewport); textEngine.Draw(canvas, text, item.TextLayout ?? textEngine.Layout(text), frame.Viewport, color, selected); }
                finally { canvas.Restore(); }
            }
        }
        finally
        {
            if (scratchPath is null && !disposed) scratchPath = path;
            else path.Dispose();
            if (itemPaint is null && !disposed) itemPaint = paint;
            else paint.Dispose();
        }
    }

    private static SKPath BuildOwnedPath(ImmutableArray<RenderContour> contours, Viewport viewport, CadFillRule fillRule)
    {
        var path = new SKPath();
        try { FillPath(path, contours, viewport, fillRule); return path; }
        catch { path.Dispose(); throw; }
    }

    private static void FillPath(SKPath path, ImmutableArray<RenderContour> contours, Viewport viewport, CadFillRule fillRule)
    {
        path.Rewind();
        path.FillType = fillRule == CadFillRule.NonZero ? SKPathFillType.Winding : SKPathFillType.EvenOdd;
        AppendContours(path, contours, viewport);
    }

    private static void FillSinglePolygon(SKPath path, ImmutableArray<Vec3> vertices, Viewport viewport)
    {
        path.Rewind();
        path.FillType = SKPathFillType.EvenOdd;
        AppendPolygon(path, vertices, true, viewport);
    }

    private static void AppendContours(SKPath path, ImmutableArray<RenderContour> contours, Viewport viewport)
    {
        if (contours.IsDefaultOrEmpty) return;
        foreach (var contour in contours)
        {
            AppendPolygon(path, contour.Points, contour.Closed, viewport);
        }
    }

    private static void AppendPolygon(SKPath path, ImmutableArray<Vec3> contourPoints, bool closed, Viewport viewport)
    {
        var count = contourPoints.IsDefault ? 0 : contourPoints.Length;
        if (count == 0)
        {
            if (closed) path.Close();
            return;
        }
        Span<SKPoint> small = stackalloc SKPoint[256];
        SKPoint[]? rented = count is > 256 and <= 65_536 ? ArrayPool<SKPoint>.Shared.Rent(count) : null;
        Span<SKPoint> points = count <= small.Length ? small[..count] :
            rented is not null ? rented.AsSpan(0, count) : GC.AllocateUninitializedArray<SKPoint>(count);
        try
        {
            for (var i = 0; i < count; i++)
            {
                var p = viewport.ToScreen(contourPoints[i]);
                points[i] = new(F(p.X), F(p.Y));
            }
            path.AddPoly(points, closed);
        }
        finally { if (rented is not null) ArrayPool<SKPoint>.Shared.Return(rented); }
    }
}
