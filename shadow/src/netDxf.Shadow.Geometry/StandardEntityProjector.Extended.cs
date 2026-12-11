using System.Collections.Immutable;
using System.Globalization;

namespace netDxf.Shadow.Geometry;

public sealed partial class StandardEntityProjector
{
    private static CadGeometry ProjectPoint(ShadowReader entity, Affine3 basis)
    {
        var pos = entity["Position"].Vector();
        var doc = entity.Snapshot is { } snap ? entity.Resolve(snap.Root) : default;
        var vars = doc.Exists ? doc["DrawingVariables"] : default;
        var pdMode = vars.Exists ? ParsePdMode(vars["PdMode"]) : 0;
        var baseShape = pdMode & 0x0F;
        var hasCircle = (pdMode & 32) != 0;
        var hasSquare = (pdMode & 64) != 0;
        if (pdMode == 0) return Curve(new LineCurve(pos, pos));
        if (baseShape == 1 && !hasCircle && !hasSquare) return CadGeometry.Empty;

        var rawSize = vars.Exists ? vars["PdSize"].Number(0) : 0;
        double size;
        if (rawSize > 1e-6) size = rawSize;
        else if (rawSize < -1e-6)
        {
            var extMin = vars["ExtMin"].Vector();
            var extMax = vars["ExtMax"].Vector();
            var diag = Vec3.Distance(extMin, extMax);
            var span = double.IsFinite(diag) && diag > 1 ? diag : 100.0;
            size = Math.Clamp(span * (-rawSize) * 0.01, 0.2, 500.0);
        }
        else size = 2.5;

        var half = size * 0.5;
        var ux = basis.X;
        var uy = basis.Y;
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        switch (baseShape)
        {
            case 0:
                contours.Add(new([new LineCurve(pos, pos)], false));
                break;
            case 2:
                contours.Add(new([new LineCurve(pos - ux * half, pos + ux * half)], false));
                contours.Add(new([new LineCurve(pos - uy * half, pos + uy * half)], false));
                break;
            case 3:
            {
                var d1 = (ux + uy) * (half * 0.7071067811865475);
                var d2 = (ux - uy) * (half * 0.7071067811865475);
                contours.Add(new([new LineCurve(pos - d1, pos + d1)], false));
                contours.Add(new([new LineCurve(pos - d2, pos + d2)], false));
                break;
            }
            case 4:
                contours.Add(new([new LineCurve(pos, pos + uy * half)], false));
                break;
        }
        if (hasCircle)
        {
            contours.Add(new([new EllipseCurve(pos, ux * (half * 0.65), uy * (half * 0.65), 0, Math.Tau)], true));
        }
        if (hasSquare)
        {
            var s = half * 0.65;
            var c0 = pos - ux * s - uy * s;
            var c1 = pos + ux * s - uy * s;
            var c2 = pos + ux * s + uy * s;
            var c3 = pos - ux * s + uy * s;
            contours.Add(new([
                new LineCurve(c0, c1), new LineCurve(c1, c2),
                new LineCurve(c2, c3), new LineCurve(c3, c0)
            ], true));
        }
        return new(contours.ToImmutable());
    }

    private static int ParsePdMode(ShadowReader value)
    {
        if (!value.Exists) return 0;
        var text = value.Text;
        if (string.IsNullOrWhiteSpace(text))
        {
            var n = value.Number(0);
            return double.IsFinite(n) ? (int)Math.Round(n) : 0;
        }
        if (int.TryParse(text, NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed)) return parsed;
        return text switch
        {
            "Dot" => 0, "Empty" => 1, "Plus" => 2, "Cross" => 3, "Line" => 4,
            "CircleDot" => 32, "CircleEmpty" => 33, "CirclePlus" => 34, "CircleCross" => 35, "CircleLine" => 36,
            "SquareDot" => 64, "SquareEmpty" => 65, "SquarePlus" => 66, "SquareCross" => 67, "SquareLine" => 68,
            "CircleSquareDot" => 96, "CircleSquareEmpty" => 97, "CircleSquarePlus" => 98, "CircleSquareCross" => 99, "CircleSquareLine" => 100,
            _ => 0
        };
    }

    private static CadGeometry ProjectRayOrXLine(ShadowReader entity, bool bidirectional)
    {
        var origin = entity["Origin"].Vector();
        var rawDir = entity["Direction"].Vector(Vec3.UnitX);
        var dir = rawDir.Length > 1e-12 ? rawDir / rawDir.Length : Vec3.UnitX;
        var doc = entity.Snapshot is { } snap ? entity.Resolve(snap.Root) : default;
        var vars = doc.Exists ? doc["DrawingVariables"] : default;
        var diag = vars.Exists ? Vec3.Distance(vars["ExtMin"].Vector(), vars["ExtMax"].Vector()) : 0;
        var span = double.IsFinite(diag) && diag > 1 && diag < 1e8 ? diag * 2.0 : 1000.0;
        var a = bidirectional ? origin - dir * span : origin;
        var b = origin + dir * span;
        return Curve(new LineCurve(a, b));
    }

    private static CadGeometry ProjectWipeout(ShadowReader entity, Affine3 basis)
    {
        var elev = entity["Elevation"].Number(0);
        var boundary = entity["ClippingBoundary"];
        var rawPts = (boundary["Vertexes"].Exists ? boundary["Vertexes"].Items : boundary.Items)
            .Select(v => v.Vector()).ToArray();
        Vec3[] ocsPts;
        if (rawPts.Length == 2)
        {
            var a = rawPts[0]; var b = rawPts[1];
            ocsPts = [
                new(a.X, a.Y, elev), new(b.X, a.Y, elev),
                new(b.X, b.Y, elev), new(a.X, b.Y, elev)
            ];
        }
        else
        {
            ocsPts = rawPts.Select(p => new Vec3(p.X, p.Y, elev)).ToArray();
        }
        if (ocsPts.Length < 3) return CadGeometry.Empty;
        var worldPts = ocsPts.Select(basis.Point).ToArray();
        var contour = Polyline(worldPts, true).Contours[0];
        var region = new CadRegion([contour], CadFillRule.EvenOdd) { Argb = CadRegion.BackgroundMaskArgb };
        var showFrame = true;
        if (entity.Snapshot is { } snap)
        {
            foreach (var obj in snap.Objects.Values)
            {
                if (obj.TypeName.EndsWith("WipeoutVariables", StringComparison.OrdinalIgnoreCase)
                    || obj.TypeName.Equals("WIPEOUTVARIABLES", StringComparison.OrdinalIgnoreCase))
                {
                    var r = snap.Read(obj.Id);
                    if (r["Frame"].Exists)
                    {
                        var f = r["Frame"].Number(1);
                        if (Math.Abs(f) < 1e-6) showFrame = false;
                    }
                    break;
                }
            }
        }
        return new(showFrame ? [contour] : [], false) { Regions = [region] };
    }

    private static CadGeometry ProjectLeader(ShadowReader entity, Affine3 basis)
    {
        var elev = entity["Elevation"].Number(0);
        var rawVerts = entity["Vertexes"].Items.Select(Position).ToArray();
        if (rawVerts.Length < 2) return CadGeometry.Empty;
        var pts = new List<Vec3>(rawVerts.Length + 1);
        foreach (var v in rawVerts)
        {
            var z = Math.Abs(v.Z) > 1e-12 ? v.Z : elev;
            pts.Add(basis.Point(new(v.X, v.Y, z)));
        }
        var style = entity["Style"];
        var arrowSize = Math.Max(0, style["ArrowSize"].Number(2.5) * Math.Max(1e-6, style["DimScaleOverall"].Number(1)));
        if (entity["HasHookline"].Boolean() && arrowSize > 1e-6 && pts.Count >= 2)
        {
            var last = pts[^1];
            var prev = pts[^2];
            var hook = entity["Hook"].Vector();
            var dir = hook.Length > 1e-9 ? basis.Direction(hook / hook.Length) :
                ((last.X - prev.X) < 0 ? -basis.X : basis.X);
            var end = last + dir * arrowSize;
            if (Vec3.Distance(last, end) > 1e-6) pts.Add(end);
        }

        ImmutableArray<CadContour> contours;
        if (string.Equals(entity["PathType"].Text, "Spline", StringComparison.OrdinalIgnoreCase) && pts.Count >= 3)
        {
            var deg = Math.Min(3, pts.Count - 1);
            var n = pts.Count;
            var m = n + deg + 1;
            var knots = ImmutableArray.CreateBuilder<double>(m);
            for (var i = 0; i < m; i++)
            {
                if (i <= deg) knots.Add(0);
                else if (i >= n) knots.Add(1);
                else knots.Add((double)(i - deg) / (n - deg));
            }
            var weights = Enumerable.Repeat(1.0, n).ToImmutableArray();
            contours = [new([new NurbsCurve(pts.ToImmutableArray(), weights, knots.ToImmutable(), deg, false)], false)];
        }
        else
        {
            contours = Polyline(pts, false).Contours;
        }

        var regions = ImmutableArray<CadRegion>.Empty;
        if (entity["ShowArrowhead"].Boolean(true) && arrowSize > 1e-6 && pts.Count >= 2)
        {
            var tip = pts[0];
            var seg = pts[1] - tip;
            var len = seg.Length;
            if (len >= arrowSize * 0.5)
            {
                var d = seg / len;
                var perp = Vec3.Cross(basis.Z, d);
                if (perp.Length > 1e-9) perp /= perp.Length;
                var hw = arrowSize / 6.0;
                var p1 = tip + d * arrowSize + perp * hw;
                var p2 = tip + d * arrowSize - perp * hw;
                regions = [new([new([new LineCurve(tip, p1), new LineCurve(p1, p2), new LineCurve(p2, tip)], true)], CadFillRule.EvenOdd)];
            }
        }
        return new(contours) { Regions = regions };
    }

    private static CadGeometry ProjectUnderlay(ShadowReader entity, Affine3 basis)
    {
        var pos = entity["Position"].Vector();
        var scale = entity["Scale"].Vector(new(1, 1, 1));
        var sx = Math.Max(1e-6, Math.Abs(scale.X));
        var sy = Math.Max(1e-6, Math.Abs(scale.Y));
        var rot = entity["Rotation"].Number(0) * Degrees;
        var xform = Affine3.Move(pos) * basis * Affine3.RotateZ(rot) * Affine3.Scale(new(sx, sy, 1));
        var boundary = entity["ClippingBoundary"];
        var rawPts = boundary.Exists
            ? (boundary["Vertexes"].Exists ? boundary["Vertexes"].Items : boundary.Items).Select(v => v.Vector()).ToArray()
            : [];
        Vec3[] localPts;
        if (rawPts.Length == 2)
        {
            var a = rawPts[0]; var b = rawPts[1];
            localPts = [new(a.X, a.Y), new(b.X, a.Y), new(b.X, b.Y), new(a.X, b.Y)];
        }
        else if (rawPts.Length >= 3) localPts = rawPts;
        else localPts = [new(0, 0), new(1, 0), new(1, 1), new(0, 1)];
        var worldPts = localPts.Select(xform.Point).ToArray();
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        contours.Add(Polyline(worldPts, true).Contours[0]);
        if (worldPts.Length == 4)
            contours.Add(new([new LineCurve(worldPts[0], worldPts[2])], false));
        return new(contours.ToImmutable());
    }

    private static CadGeometry ProjectPolygonMesh(ShadowReader entity)
    {
        var verts = entity["Vertexes"].Items.Select(Position).ToArray();
        var u = (int)Math.Round(entity["U"].Number(0));
        var v = (int)Math.Round(entity["V"].Number(0));
        if (u < 2 || v < 2 || verts.Length < u * v) return CadGeometry.Empty;
        var closedU = entity["IsClosedInU"].Boolean();
        var closedV = entity["IsClosedInV"].Boolean();
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        for (var r = 0; r < u; r++)
        {
            var rowPts = new Vec3[v];
            for (var c = 0; c < v; c++) rowPts[c] = verts[r * v + c];
            contours.AddRange(Polyline(rowPts, closedV).Contours);
        }
        for (var c = 0; c < v; c++)
        {
            var colPts = new Vec3[u];
            for (var r = 0; r < u; r++) colPts[r] = verts[r * v + c];
            contours.AddRange(Polyline(colPts, closedU).Contours);
        }
        return new(contours.ToImmutable());
    }

    private static CadGeometry ProjectMLine(ShadowReader entity, Affine3 basis)
    {
        var elev = entity["Elevation"].Number(0);
        var verts = entity["Vertexes"].Items
            .Select(v => { var p = Position(v); return basis.Point(new(p.X, p.Y, Math.Abs(p.Z) > 1e-12 ? p.Z : elev)); })
            .ToArray();
        if (verts.Length < 2) return CadGeometry.Empty;
        var scale = entity["Scale"].Number(1);
        var closed = entity["IsClosed"].Boolean();
        var just = entity["Justification"].Text;
        var style = entity["Style"];
        var offsets = style["Elements"].Items.Select(e => e["Offset"].Number(0) * scale).ToArray();
        if (offsets.Length == 0) offsets = [0.5 * scale, -0.5 * scale];
        var minOff = offsets.Min();
        var maxOff = offsets.Max();
        var shift = string.Equals(just, "Top", StringComparison.OrdinalIgnoreCase) ? -maxOff
            : string.Equals(just, "Bottom", StringComparison.OrdinalIgnoreCase) ? -minOff : 0.0;
        for (var i = 0; i < offsets.Length; i++) offsets[i] += shift;

        var n = verts.Length;
        var miters = new Vec3[n];
        for (var i = 0; i < n; i++)
        {
            var prevV = i > 0 ? verts[i] - verts[i - 1] : closed ? verts[0] - verts[n - 1] : verts[1] - verts[0];
            var nextV = i + 1 < n ? verts[i + 1] - verts[i] : closed ? verts[0] - verts[n - 1] : prevV;
            var prevD = prevV.Length > 1e-12 ? prevV / prevV.Length : basis.X;
            var nextD = nextV.Length > 1e-12 ? nextV / nextV.Length : prevD;
            var n1 = Vec3.Cross(basis.Z, prevD); if (n1.Length > 1e-12) n1 /= n1.Length;
            var n2 = Vec3.Cross(basis.Z, nextD); if (n2.Length > 1e-12) n2 /= n2.Length;
            var bis = n1 + n2;
            if (bis.Length > 1e-6)
            {
                var u = bis / bis.Length;
                var cosH = Math.Clamp(Vec3.Dot(u, n1), 0.25, 1.0);
                miters[i] = u * (1.0 / cosH);
            }
            else miters[i] = n1;
        }

        var contours = ImmutableArray.CreateBuilder<CadContour>();
        foreach (var off in offsets)
        {
            var pts = new Vec3[n];
            for (var i = 0; i < n; i++) pts[i] = verts[i] + miters[i] * off;
            contours.AddRange(Polyline(pts, closed).Contours);
        }
        var lo = offsets.Min();
        var hi = offsets.Max();
        if (!closed && offsets.Length >= 2)
        {
            if (!entity["NoStartCaps"].Boolean())
                contours.Add(new([new LineCurve(verts[0] + miters[0] * lo, verts[0] + miters[0] * hi)], false));
            if (!entity["NoEndCaps"].Boolean())
                contours.Add(new([new LineCurve(verts[n - 1] + miters[n - 1] * lo, verts[n - 1] + miters[n - 1] * hi)], false));
        }

        var regions = ImmutableArray<CadRegion>.Empty;
        var flagsText = style["Flags"].Text;
        if (flagsText.Contains("Fill", StringComparison.OrdinalIgnoreCase) && offsets.Length >= 2)
        {
            var ring = new List<Vec3>(n * 2);
            for (var i = 0; i < n; i++) ring.Add(verts[i] + miters[i] * hi);
            for (var i = n - 1; i >= 0; i--) ring.Add(verts[i] + miters[i] * lo);
            var fc = style["FillColor"];
            uint? fillArgb = fc.Exists && !fc["IsByLayer"].Boolean() && !fc["IsByBlock"].Boolean()
                ? 0xff000000u | ((uint)fc["R"].Number(128) << 16) | ((uint)fc["G"].Number(128) << 8) | (uint)fc["B"].Number(128)
                : null;
            regions = [new(Polyline(ring, true).Contours, CadFillRule.NonZero) { Argb = fillArgb }];
        }
        return new(contours.ToImmutable()) { Regions = regions };
    }

    private static CadGeometry ProjectTolerance(ShadowReader entity, Affine3 basis)
    {
        var pos = entity["Position"].Vector();
        var rot = entity["Rotation"].Number(0) * Degrees;
        var frame = basis * Affine3.RotateZ(rot);
        var xDir = frame.X;
        var yDir = frame.Y;
        var h = Math.Max(0.25, entity["TextHeight"].Number(2.5));
        var rowH = h * 1.8;
        var padX = h * 0.4;

        var rows = new List<List<string>>();
        foreach (var entryName in new[] { "Entry1", "Entry2" })
        {
            var e = entity[entryName];
            if (!e.Exists) continue;
            var cells = new List<string>();
            var sym = e["GeometricSymbol"].Text;
            if (!string.IsNullOrEmpty(sym) && !sym.Equals("None", StringComparison.OrdinalIgnoreCase))
                cells.Add(MapGdtSymbol(sym));
            foreach (var tolName in new[] { "Tolerance1", "Tolerance2" })
            {
                var tv = e[tolName];
                if (!tv.Exists) continue;
                var val = tv["Value"].Text;
                if (!string.IsNullOrWhiteSpace(val))
                {
                    var prefix = tv["ShowDiameterSymbol"].Boolean() ? "⌀" : "";
                    cells.Add(prefix + val);
                }
            }
            foreach (var datName in new[] { "Datum1", "Datum2", "Datum3" })
            {
                var dv = e[datName];
                if (!dv.Exists) continue;
                var val = dv["Value"].Text;
                if (!string.IsNullOrWhiteSpace(val)) cells.Add(val);
            }
            if (cells.Count > 0) rows.Add(cells);
        }
        var datumId = entity["DatumIdentifier"].Text;
        if (!string.IsNullOrWhiteSpace(datumId)) rows.Add([datumId]);
        if (rows.Count == 0) return CadGeometry.Empty;

        var boxContours = ImmutableArray.CreateBuilder<CadContour>();
        var components = ImmutableArray.CreateBuilder<CadComponent>();
        var textIdx = 0;
        for (var r = 0; r < rows.Count; r++)
        {
            var yTop = -r * rowH;
            var yBot = yTop - rowH;
            var xCur = 0.0;
            foreach (var cell in rows[r])
            {
                var cw = Math.Max(1, cell.Length) * h * 0.72 + padX * 2.0;
                var p0 = pos + xDir * xCur + yDir * yBot;
                var p1 = pos + xDir * (xCur + cw) + yDir * yBot;
                var p2 = pos + xDir * (xCur + cw) + yDir * yTop;
                var p3 = pos + xDir * xCur + yDir * yTop;
                boxContours.Add(new([
                    new LineCurve(p0, p1), new LineCurve(p1, p2),
                    new LineCurve(p2, p3), new LineCurve(p3, p0)
                ], true));
                var text = new CadText(cell, pos + xDir * (xCur + padX) + yDir * (yBot + (rowH - h) * 0.5),
                    xDir, yDir, h, "sans-serif", "BaselineLeft", false, 0);
                components.Add(new($"cell-{textIdx++}", new([], Text: text)));
                xCur += cw;
            }
        }
        components.Insert(0, new("frames", new(boxContours.ToImmutable())));
        return new([]) { Components = components.ToImmutable() };
    }

    private static string MapGdtSymbol(string name) => name switch
    {
        "Position" => "⌖", "Concentricity" => "◎", "Symmetry" => "⌯",
        "Parallelism" => "∥", "Perpendicularity" => "⊥", "Angularity" => "∠",
        "Cylindricity" => "⌭", "Flatness" => "⏥", "Roundness" => "○",
        "Straightness" => "—", "ProfileSurface" => "⌓", "ProfileLine" => "⌒",
        "CircularRunout" => "↗", "TotalRunout" => "⌰",
        _ => name
    };

    private static CadGeometry ProjectMultiLeader(ShadowReader entity, Affine3 basis)
    {
        var context = entity["Context"];
        if (!context.Exists) return CadGeometry.Empty;
        var props = entity["Properties"];
        var arrowSize = Math.Max(0, props["ArrowheadSize"].Number(props["ArrowSize"].Number(2.5)));
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        var regions = ImmutableArray.CreateBuilder<CadRegion>();

        foreach (var node in context["Leaders"].Items)
        {
            var landing = node["LastLeaderPoint"].Vector();
            var dogleg = node["DoglegVector"].Vector(Vec3.UnitX);
            var dogLen = node["DoglegLength"].Number(0);
            if (Math.Abs(dogLen) > 1e-6 && dogleg.Length > 1e-12)
            {
                var dEnd = landing + (dogleg / dogleg.Length) * dogLen;
                contours.Add(new([new LineCurve(landing, dEnd)], false));
            }
            foreach (var line in node["Lines"].Items)
            {
                var pts = line["Vertices"].Items.Select(v => v.Vector()).ToList();
                if (pts.Count == 0) continue;
                if (Vec3.Distance(pts[^1], landing) > 1e-6) pts.Add(landing);
                if (pts.Count >= 2) contours.AddRange(Polyline(pts, false).Contours);
                if (arrowSize > 1e-6 && pts.Count >= 2)
                {
                    var tip = pts[0];
                    var seg = pts[1] - tip;
                    var slen = seg.Length;
                    if (slen >= arrowSize * 0.5)
                    {
                        var dir = seg / slen;
                        var perp = Vec3.Cross(basis.Z, dir);
                        if (perp.Length > 1e-9) perp /= perp.Length;
                        var hw = arrowSize / 6.0;
                        var p1 = tip + dir * arrowSize + perp * hw;
                        var p2 = tip + dir * arrowSize - perp * hw;
                        regions.Add(new([new([new LineCurve(tip, p1), new LineCurve(p1, p2), new LineCurve(p2, tip)], true)], CadFillRule.EvenOdd));
                    }
                }
            }
        }

        var mtext = context["MText"];
        var txt = mtext.Exists ? mtext["Text"].Text : string.Empty;
        var hasLines = contours.Count > 0 || regions.Count > 0;
        var hasText = !string.IsNullOrWhiteSpace(txt);
        if (!hasLines && !hasText) return CadGeometry.Empty;
        if (!hasText) return new(contours.ToImmutable()) { Regions = regions.ToImmutable() };

        var tPos = mtext["Position"].Vector();
        var tH = Math.Max(0.25, context["TextHeight"].Number(2.5));
        var tW = Math.Max(0, mtext["Width"].Number(0));
        var rot = mtext["Rotation"].Number(0);
        var tf = basis * Affine3.RotateZ(rot);
        var cadText = new CadText(txt, tPos, tf.X, tf.Y, tH, "sans-serif", "MiddleLeft", true, tW);
        if (!hasLines) return new([], Text: cadText);

        var comps = ImmutableArray.CreateBuilder<CadComponent>(2);
        comps.Add(new("leaders", new(contours.ToImmutable()) { Regions = regions.ToImmutable() }));
        comps.Add(new("mtext", new([], Text: cadText)));
        return new([]) { Components = comps.ToImmutable() };
    }

    private static CadGeometry ProjectStoredTable(ShadowReader entity, Affine3 basis)
    {
        var grid = entity["Grid"];
        if (!grid.Exists) return CadGeometry.Empty;
        var rowHeights = grid["RowHeights"].Items.Select(r => Math.Max(0.5, r.Number(5.0))).ToArray();
        var colWidths = grid["ColumnWidths"].Items.Select(c => Math.Max(1.0, c.Number(20.0))).ToArray();
        if (rowHeights.Length == 0 || colWidths.Length == 0) return CadGeometry.Empty;

        var pos = entity["Position"].Vector();
        var xDir = basis.X;
        var yDir = basis.Y;
        var totalW = colWidths.Sum();
        var totalH = rowHeights.Sum();
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        var y = 0.0;
        for (var r = 0; r < rowHeights.Length; r++)
        {
            contours.Add(new([new LineCurve(pos - yDir * y, pos + xDir * totalW - yDir * y)], false));
            y += rowHeights[r];
        }
        contours.Add(new([new LineCurve(pos - yDir * totalH, pos + xDir * totalW - yDir * totalH)], false));
        var x = 0.0;
        for (var c = 0; c < colWidths.Length; c++)
        {
            contours.Add(new([new LineCurve(pos + xDir * x, pos + xDir * x - yDir * totalH)], false));
            x += colWidths[c];
        }
        contours.Add(new([new LineCurve(pos + xDir * totalW, pos + xDir * totalW - yDir * totalH)], false));

        var components = ImmutableArray.CreateBuilder<CadComponent>();
        components.Add(new("grid", new(contours.ToImmutable())));
        var cells = grid["Cells"].Items.ToImmutableArray();
        var nCols = colWidths.Length;
        var yAcc = 0.0;
        var cellIdx = 0;
        for (var r = 0; r < rowHeights.Length; r++)
        {
            var xAcc = 0.0;
            for (var c = 0; c < nCols; c++)
            {
                var i = r * nCols + c;
                if (i < cells.Length)
                {
                    var lit = cells[i]["LiteralValue"].Text;
                    if (!string.IsNullOrWhiteSpace(lit))
                    {
                        var th = Math.Clamp(rowHeights[r] * 0.45, 0.25, rowHeights[r] * 0.8);
                        var origin = pos + xDir * (xAcc + colWidths[c] * 0.5) - yDir * (yAcc + rowHeights[r] * 0.5);
                        var ct = new CadText(lit, origin, xDir, yDir, th, "sans-serif", "MiddleCenter", true, colWidths[c] * 0.9);
                        components.Add(new($"cell-{cellIdx++}", new([], Text: ct)));
                    }
                }
                xAcc += colWidths[c];
            }
            yAcc += rowHeights[r];
        }
        return components.Count == 1 ? components[0].Geometry : new([]) { Components = components.ToImmutable() };
    }

    private static ImmutableArray<CadRegion> BuildMTextBackgroundRegions(ShadowReader entity, CadText t)
    {
        if (string.IsNullOrWhiteSpace(t.Content)) return [];
        var bg = entity["BackgroundFill"];
        var flagsText = bg["Flags"].Text;
        var useCanvas = flagsText.Contains("UseBackgroundColor", StringComparison.OrdinalIgnoreCase);
        uint bgArgb = CadRegion.BackgroundMaskArgb;
        if (!useCanvas)
        {
            if (bg["TrueColor"].Exists)
            {
                var tc = (uint)bg["TrueColor"].Number(0);
                bgArgb = 0xff000000u | (tc & 0x00ffffffu);
            }
            else if (bg["ColorIndex"].Exists)
            {
                var aci = (int)Math.Round(bg["ColorIndex"].Number(0));
                if (aci is > 0 and < 256)
                    bgArgb = ResolveBasicAciArgb(aci);
            }
        }
        var borderFactor = Math.Clamp(bg["ScaleFactor"].Number(1.5), 1.0, 5.0);
        var lines = t.Content.Split(["\\P", "\n"], StringSplitOptions.None);
        var lineCount = Math.Max(1, lines.Length);
        var maxChars = Math.Max(1, lines.Max(l => l.Length));
        var boxW = t.Width > 1e-6 ? t.Width : maxChars * t.Height * 0.62;
        var spacing = t.LineSpacing?.Factor ?? 1.0;
        var boxH = lineCount * t.Height * Math.Max(0.5, spacing) * 1.35;
        var margin = t.Height * Math.Max(0.15, borderFactor - 1.0) * 0.5;
        var align = t.Alignment ?? string.Empty;
        var x0 = align.Contains("Center", StringComparison.OrdinalIgnoreCase) ? -boxW * 0.5 - margin
            : align.Contains("Right", StringComparison.OrdinalIgnoreCase) ? -boxW - margin : -margin;
        var x1 = x0 + boxW + margin * 2.0;
        var y0 = align.Contains("Top", StringComparison.OrdinalIgnoreCase) ? -boxH - margin
            : align.Contains("Middle", StringComparison.OrdinalIgnoreCase) ? -boxH * 0.5 - margin : -margin;
        var y1 = y0 + boxH + margin * 2.0;
        var p0 = t.Origin + t.XAxis * x0 + t.YAxis * y0;
        var p1 = t.Origin + t.XAxis * x1 + t.YAxis * y0;
        var p2 = t.Origin + t.XAxis * x1 + t.YAxis * y1;
        var p3 = t.Origin + t.XAxis * x0 + t.YAxis * y1;
        return [new([new([new LineCurve(p0, p1), new LineCurve(p1, p2), new LineCurve(p2, p3), new LineCurve(p3, p0)], true)], CadFillRule.EvenOdd) { Argb = bgArgb }];
    }

    private static uint ResolveBasicAciArgb(int index) => index switch
    {
        1 => 0xffff0000u, 2 => 0xffffff00u, 3 => 0xff00ff00u, 4 => 0xff00ffffu,
        5 => 0xff0000ffu, 6 => 0xffff00ffu, 7 => 0xffffffffu, 8 => 0xff808080u,
        9 => 0xffc0c0c0u, 250 => 0xff333333u, 251 => 0xff505050u, 252 => 0xff696969u,
        253 => 0xff828282u, 254 => 0xffbebebeu, 255 => 0xffffffffu,
        _ => 0xff28303au
    };
}
