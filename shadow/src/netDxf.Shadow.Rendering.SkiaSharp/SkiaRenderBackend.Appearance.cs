using global::SkiaSharp;
using netDxf.Shadow.Geometry;

namespace netDxf.Shadow.Rendering.SkiaSharp;

public sealed partial class SkiaRenderBackend
{
    private void DrawRegions(SKCanvas canvas, RenderItem item, RenderFrame frame, SKPaint paint, SKPath path, bool selected)
    {
        if (item.Regions.IsDefaultOrEmpty) return;
        foreach (var region in item.Regions)
        {
            if (region.Contours.IsDefaultOrEmpty) continue;
            FillPath(path, region.Contours, frame.Viewport, region.FillRule);
            var color = paint.Color;
            var ink = region.Argb == CadRegion.BackgroundMaskArgb
                ? new SKColor(frame.Background)
                : (selected ? color : new SKColor(RenderPaint.Resolve(region.Argb, (uint)color)));
            var shader = !selected && region.Gradient is { } gradient ? GetCachedGradientShader(gradient, frame.Viewport, ink.Alpha) : null;
            paint.Style = SKPaintStyle.Fill; paint.Shader = shader;
            // Shader stops already contain the occurrence/run opacity. White prevents applying it twice.
            paint.Color = shader is not null ? SKColors.White : ink;
            try { canvas.DrawPath(path, paint); }
            finally { paint.Color = color; paint.Shader = null; paint.Style = SKPaintStyle.Stroke; }
        }
    }
    private SKShader GetCachedGradientShader(CadGradient gradient, Viewport viewport, byte alpha)
    {
        var key = (gradient, viewport, alpha);
        if (gradientShaders.TryGetValue(key, out var cached)) return cached;
        if (gradientShaders.Count >= 64)
        {
            foreach (var old in gradientShaders.Values) old.Dispose();
            gradientShaders.Clear();
        }
        var shader = GradientShader(gradient, viewport, alpha);
        gradientShaders[key] = shader;
        return shader;
    }
    private static SKShader GradientShader(CadGradient gradient, Viewport viewport, byte alpha)
    {
        var plan = GradientPlan.Create(gradient, alpha);
        var origin = viewport.ToScreen(gradient.Frame.Translation);
        var scale = viewport.PixelsPerUnit;
        var matrix = new SKMatrix
        {
            ScaleX = F(gradient.Frame.X.X * scale), SkewY = F(-gradient.Frame.X.Y * scale),
            SkewX = F(gradient.Frame.Y.X * scale), ScaleY = F(-gradient.Frame.Y.Y * scale),
            TransX = F(origin.X), TransY = F(origin.Y), Persp2 = 1
        };
        var n = plan.Colors.Length;
        var colors = new SKColor[n];
        var positions = new float[n];
        for (var i = 0; i < n; i++)
        {
            colors[i] = new SKColor(plan.Colors[i]);
            positions[i] = F(plan.Positions[i]);
        }
        return plan.Radial
            ? SKShader.CreateRadialGradient(new(F(plan.Start.X), F(plan.Start.Y)), F(plan.Radius), colors, positions, SKShaderTileMode.Clamp, matrix)
            : SKShader.CreateLinearGradient(new(F(plan.Start.X), F(plan.Start.Y)), new(F(plan.End.X), F(plan.End.Y)), colors, positions, SKShaderTileMode.Clamp, matrix);
    }
    private void DrawImage(SKCanvas canvas, CadImage reference, RenderFrame frame, SKPaint stroke, SKPath path, bool selected)
    {
        if (reference.Corners.Length != 4) return;
        var image = selected ? null : images?.Resolve(reference.FileName);
        if (image is null)
        {
            var vertices = !reference.ClipOutside && !reference.ClipPolygon.IsEmpty ? reference.ClipPolygon : reference.Corners;
            FillSinglePolygon(path, vertices, frame.Viewport);
            canvas.DrawPath(path, stroke); return;
        }
        var origin = frame.Viewport.ToScreen(reference.Corners[3]);
        var right = frame.Viewport.ToScreen(reference.Corners[2]);
        var bottom = frame.Viewport.ToScreen(reference.Corners[0]);
        var matrix = new SKMatrix
        {
            ScaleX = F((right.X - origin.X) / image.Width), SkewY = F((right.Y - origin.Y) / image.Width),
            SkewX = F((bottom.X - origin.X) / image.Height), ScaleY = F((bottom.Y - origin.Y) / image.Height),
            TransX = F(origin.X), TransY = F(origin.Y), Persp2 = 1
        };
        var paint = imagePaint ?? CreateImagePaint(); imagePaint = null;
        try
        {
            paint.Color = new SKColor(255, 255, 255, stroke.Color.Alpha);
            paint.ColorFilter = GetCachedImageFilter(reference, frame.Background);
            canvas.Save();
            try
            {
                if (!reference.ClipPolygon.IsDefaultOrEmpty)
                {
                    FillSinglePolygon(path, reference.ClipPolygon, frame.Viewport);
                    canvas.ClipPath(path, reference.ClipOutside ? SKClipOperation.Difference : SKClipOperation.Intersect, true);
                }
                canvas.Concat(in matrix); canvas.DrawImage(image, 0, 0, paint);
            }
            finally { canvas.Restore(); paint.ColorFilter = null; }
        }
        finally
        {
            if (imagePaint is null && !disposed) imagePaint = paint;
            else paint.Dispose();
        }
    }
    private SKColorFilter? GetCachedImageFilter(CadImage image, uint background)
    {
        if (!double.IsFinite(image.Brightness) || !double.IsFinite(image.Contrast) || !double.IsFinite(image.Fade))
            throw new ArgumentException("Image display adjustments must be finite.");
        if (image.Brightness == 0.5 && image.Contrast == 0.5 && image.Fade == 0) return null;
        var key = (image.Brightness, image.Contrast, image.Fade, background);
        if (imageFilters.TryGetValue(key, out var cached)) return cached;
        if (imageFilters.Count >= 32) { foreach (var old in imageFilters.Values) old.Dispose(); imageFilters.Clear(); }
        var contrast = Math.Clamp(image.Contrast, 0, 1) * 2;
        var fade = Math.Clamp(image.Fade, 0, 1);
        var gain = F(contrast * (1 - fade));
        var offset = (127.5 * (1 - contrast) + (Math.Clamp(image.Brightness, 0, 1) - 0.5) * 255) * (1 - fade);
        var bg = new SKColor(background);
        var filter = SKColorFilter.CreateColorMatrix([
            gain, 0, 0, 0, F(offset + fade * bg.Red),
            0, gain, 0, 0, F(offset + fade * bg.Green),
            0, 0, gain, 0, F(offset + fade * bg.Blue),
            0, 0, 0, 1, 0]);
        imageFilters[key] = filter;
        return filter;
    }
}
