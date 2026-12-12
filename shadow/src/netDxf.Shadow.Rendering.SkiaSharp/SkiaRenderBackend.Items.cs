using System.Buffers;
using System.Collections.Immutable;
using global::SkiaSharp;
using netDxf.Shadow.Geometry;

namespace netDxf.Shadow.Rendering.SkiaSharp;

public sealed partial class SkiaRenderBackend
{
    private sealed class RetainedWorldBatch(uint color, float screenWidth, SKPath path, Bounds2 bounds) : IDisposable
    {
        public uint Color { get; } = color;
        public float ScreenWidth { get; } = screenWidth;
        public SKPath Path { get; } = path;
        public Bounds2 Bounds { get; } = bounds;
        public void Dispose() => Path.Dispose();
    }

    private readonly record struct RetainedDrawStep(RetainedWorldBatch? Batch, int ItemIndex);

    private sealed class RetainedWorldScene(RenderScene scene, Vec3 origin, List<RetainedDrawStep> steps, List<RetainedWorldBatch> ownedBatches, int simpleItemCount) : IDisposable
    {
        public RenderScene Scene { get; } = scene;
        public Vec3 Origin { get; } = origin;
        public List<RetainedDrawStep> Steps { get; } = steps;
        public List<RetainedWorldBatch> OwnedBatches { get; } = ownedBatches;
        public int SimpleItemCount { get; } = simpleItemCount;
        public void Dispose()
        {
            foreach (var b in OwnedBatches) b.Dispose();
            OwnedBatches.Clear();
        }
    }

    private void ApplyClip(SKCanvas canvas, RenderClip clip, Viewport viewport)
    {
        var key = (clip, viewport);
        if (!clipPaths.TryGetValue(key, out var path))
        {
            path = BuildOwnedPath(clip.Contours, viewport, CadFillRule.EvenOdd);
            if (clipPaths.Count >= 32) { foreach (var old in clipPaths.Values) old.Dispose(); clipPaths.Clear(); }
            clipPaths[key] = path;
        }
        canvas.ClipPath(path, clip.Inverted ? SKClipOperation.Difference : SKClipOperation.Intersect, true);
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

    private static bool IsBatchableOpaqueNoDots(RenderItem item)
    {
        if (!item.Style.Visible || !IsBatchableSimpleStroke(item)) return false;
        if ((item.Style.Argb >> 24) != 0xFF) return false;
        foreach (var c in item.Contours)
        {
            if (c.Points.Length == 2 && c.Points[0] == c.Points[1]) return false;
        }
        return true;
    }

    private RetainedWorldScene? GetOrBuildRetainedWorldScene(RenderScene scene)
    {
        if (retainedWorldScene is { } existing && ReferenceEquals(existing.Scene, scene))
            return existing;
        var b = scene.Bounds;
        if (b.IsEmpty || !double.IsFinite(b.MinX) || !double.IsFinite(b.MaxX) || !double.IsFinite(b.MinY) || !double.IsFinite(b.MaxY))
            return null;
        var bw = b.MaxX - b.MinX;
        var bh = b.MaxY - b.MinY;
        if (!double.IsFinite(bw) || !double.IsFinite(bh) || bw > 1e6 || bh > 1e6)
            return null;

        var origin = new Vec3((b.MinX + b.MaxX) * 0.5, (b.MinY + b.MaxY) * 0.5, 0);
        var items = scene.Items;
        var steps = new List<RetainedDrawStep>();
        var owned = new List<RetainedWorldBatch>();
        SKPath? runPath = null;
        var runBounds = Bounds2.Empty;
        uint runColor = 0;
        float runWidth = 0;
        int runWidthBits = 0;
        var simpleCount = 0;

        try
        {
            for (var i = 0; i < items.Length; i++)
            {
                var item = items[i];
                if (!item.Style.Visible) continue;
                if (IsBatchableOpaqueNoDots(item))
                {
                    var color = item.Style.Argb;
                    var width = (float)Math.Max(1, item.Style.Lineweight * 96 / 25.4);
                    var widthBits = BitConverter.SingleToInt32Bits(width);
                    if (runPath is not null && (color != runColor || widthBits != runWidthBits))
                    {
                        FlushRun();
                    }
                    if (runPath is null)
                    {
                        runPath = new SKPath { FillType = SKPathFillType.EvenOdd };
                        runColor = color;
                        runWidth = width;
                        runWidthBits = widthBits;
                        runBounds = item.Bounds;
                    }
                    else
                    {
                        runBounds = runBounds.Union(item.Bounds);
                    }
                    if (!TryAppendContoursLocal(runPath, item.Contours, origin))
                    {
                        runPath.Dispose();
                        foreach (var ob in owned) ob.Dispose();
                        return null;
                    }
                    simpleCount++;
                    continue;
                }
                FlushRun();
                steps.Add(new RetainedDrawStep(null, i));
            }
            FlushRun();
        }
        catch
        {
            runPath?.Dispose();
            foreach (var ob in owned) ob.Dispose();
            throw;
        }

        retainedWorldScene?.Dispose();
        retainedWorldScene = new RetainedWorldScene(scene, origin, steps, owned, simpleCount);
        return retainedWorldScene;

        void FlushRun()
        {
            if (runPath is null) return;
            var batch = new RetainedWorldBatch(runColor, runWidth, runPath, runBounds);
            owned.Add(batch);
            steps.Add(new RetainedDrawStep(batch, -1));
            runPath = null;
            runBounds = Bounds2.Empty;
        }
    }

    private static bool TryAppendContoursLocal(SKPath path, ImmutableArray<RenderContour> contours, Vec3 origin)
    {
        if (contours.IsDefaultOrEmpty) return true;
        Span<SKPoint> small = stackalloc SKPoint[256];
        foreach (var contour in contours)
        {
            var pts = contour.Points;
            var count = pts.IsDefault ? 0 : pts.Length;
            if (count == 0)
            {
                if (contour.Closed) path.Close();
                continue;
            }
            SKPoint[]? rented = count is > 256 and <= 65_536 ? ArrayPool<SKPoint>.Shared.Rent(count) : null;
            Span<SKPoint> skPts = count <= small.Length ? small[..count] :
                rented is not null ? rented.AsSpan(0, count) : GC.AllocateUninitializedArray<SKPoint>(count);
            try
            {
                for (var i = 0; i < count; i++)
                {
                    var p = pts[i];
                    var dx = p.X - origin.X;
                    var dy = p.Y - origin.Y;
                    if (!double.IsFinite(dx) || !double.IsFinite(dy)) return false;
                    var fx = (float)dx;
                    var fy = (float)dy;
                    if (!float.IsFinite(fx) || !float.IsFinite(fy)) return false;
                    skPts[i] = new SKPoint(fx, fy);
                }
                path.AddPoly(skPts, contour.Closed);
            }
            finally { if (rented is not null) ArrayPool<SKPoint>.Shared.Return(rented); }
        }
        return true;
    }

    private void DrawVisibleItemsBatched(SKCanvas target, RenderFrame frame, List<int> indices, CancellationToken cancellationToken)
    {
        var ppu = frame.Viewport.PixelsPerUnit;
        if (ppu > 1e-6 && ppu < 1e6 && frame.Scene.Items.Length >= 32)
        {
            var retained = GetOrBuildRetainedWorldScene(frame.Scene);
            if (retained is not null && retained.SimpleItemCount > 0 && indices.Count * 2 >= retained.SimpleItemCount)
            {
                DrawRetainedWorldScene(target, frame, retained, cancellationToken);
                return;
            }
        }

        var items = frame.Scene.Items;
        var batch = batchPath ?? new SKPath(); batchPath = null;
        var paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
        var hasBatch = false;
        uint batchColor = 0;
        float batchWidth = 0;
        try
        {
            batch.Rewind();
            batch.FillType = SKPathFillType.EvenOdd;
            for (var i = 0; i < indices.Count; i++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                var item = items[indices[i]];
                if (!item.Style.Visible) continue;
                if (IsBatchableOpaqueNoDots(item))
                {
                    var color = item.Style.Argb;
                    var width = (float)Math.Max(1, item.Style.Lineweight * 96 / 25.4);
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
                if (hasBatch) FlushBatch();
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
            paint.StrokeCap = SKStrokeCap.Round;
            paint.StrokeJoin = SKStrokeJoin.Round;
            target.DrawPath(batch, paint);
            batch.Rewind();
            hasBatch = false;
        }
    }

    private void DrawRetainedWorldScene(SKCanvas target, RenderFrame frame, RetainedWorldScene retained, CancellationToken cancellationToken)
    {
        var vp = frame.Viewport;
        var ppu = vp.PixelsPerUnit;
        var tx = (retained.Origin.X - vp.Center.X) * ppu + vp.Width * 0.5;
        var ty = (vp.Center.Y - retained.Origin.Y) * ppu + vp.Height * 0.5;
        var worldToScreen = SKMatrix.CreateScaleTranslation(F(ppu), F(-ppu), F(tx), F(ty));
        var visible = vp.WorldBounds;
        var items = frame.Scene.Items;
        var paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
        var worldPushed = false;
        try
        {
            for (var i = 0; i < retained.Steps.Count; i++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                var step = retained.Steps[i];
                if (step.Batch is { } batch)
                {
                    if (!batch.Bounds.IsEmpty && !batch.Bounds.Intersects(visible))
                        continue;
                    if (!worldPushed)
                    {
                        target.Save();
                        target.Concat(in worldToScreen);
                        worldPushed = true;
                    }
                    paint.Color = new SKColor(batch.Color);
                    paint.Style = SKPaintStyle.Stroke;
                    paint.Shader = null;
                    paint.StrokeWidth = F(batch.ScreenWidth / ppu);
                    paint.StrokeCap = SKStrokeCap.Round;
                    paint.StrokeJoin = SKStrokeJoin.Round;
                    target.DrawPath(batch.Path, paint);
                }
                else
                {
                    var item = items[step.ItemIndex];
                    if (!item.Bounds.IsEmpty && !item.Bounds.Intersects(visible))
                        continue;
                    if (worldPushed)
                    {
                        target.Restore();
                        worldPushed = false;
                    }
                    if (itemPaint is null) { itemPaint = paint; paint = null!; }
                    DrawItem(target, item, frame, item.Style.Argb, false);
                    paint = itemPaint ?? CreateItemPaint(); itemPaint = null;
                }
            }
            if (worldPushed)
            {
                target.Restore();
                worldPushed = false;
            }
        }
        finally
        {
            if (worldPushed) target.Restore();
            if (paint is not null)
            {
                if (itemPaint is null && !disposed) itemPaint = paint;
                else paint.Dispose();
            }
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
            paint.StrokeCap = SKStrokeCap.Round; paint.StrokeJoin = SKStrokeJoin.Round;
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
