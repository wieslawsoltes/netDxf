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
        var flagsText = style["Flags"].Text;
        var flagsInt = int.TryParse(flagsText, NumberStyles.Integer, CultureInfo.InvariantCulture, out var fi) ? fi : 0;
        bool HasFlag(string name, int bit) =>
            flagsText.Contains(name, StringComparison.OrdinalIgnoreCase) || (flagsInt & bit) != 0;
        var startAngleDeg = Math.Clamp(style["StartAngle"].Number(90.0), 10.0, 170.0);
        var endAngleDeg = Math.Clamp(style["EndAngle"].Number(90.0), 10.0, 170.0);
        var elemList = style["Elements"].Items.Select(e =>
        {
            var c = e["Color"];
            uint? argb = c.Exists && !c["IsByLayer"].Boolean() && !c["IsByBlock"].Boolean()
                ? 0xff000000u | ((uint)c["R"].Number(255) << 16) | ((uint)c["G"].Number(255) << 8) | (uint)c["B"].Number(255)
                : null;
            return (Offset: e["Offset"].Number(0) * scale, Argb: argb);
        }).ToArray();
        if (elemList.Length == 0) elemList = [(0.5 * scale, null), (-0.5 * scale, null)];
        var minOff = elemList.Min(e => e.Offset);
        var maxOff = elemList.Max(e => e.Offset);
        var shift = string.Equals(just, "Top", StringComparison.OrdinalIgnoreCase) ? -maxOff
            : string.Equals(just, "Bottom", StringComparison.OrdinalIgnoreCase) ? -minOff : 0.0;
        var offsets = new double[elemList.Length];
        for (var i = 0; i < elemList.Length; i++) offsets[i] = elemList[i].Offset + shift;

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
            if (!closed && i == 0 && Math.Abs(startAngleDeg - 90.0) > 0.1)
            {
                var cot = 1.0 / Math.Tan(startAngleDeg * Degrees);
                miters[i] = n1 + nextD * cot;
            }
            else if (!closed && i + 1 == n && Math.Abs(endAngleDeg - 90.0) > 0.1)
            {
                var cot = 1.0 / Math.Tan(endAngleDeg * Degrees);
                miters[i] = n1 - prevD * cot;
            }
            else
            {
                var bis = n1 + n2;
                if (bis.Length > 1e-6)
                {
                    var u = bis / bis.Length;
                    var cosH = Math.Clamp(Vec3.Dot(u, n1), 0.25, 1.0);
                    miters[i] = u * (1.0 / cosH);
                }
                else miters[i] = n1;
            }
        }

        var contours = ImmutableArray.CreateBuilder<CadContour>();
        var strokeGroups = ImmutableArray.CreateBuilder<CadStrokeGroup>();
        for (var eIdx = 0; eIdx < offsets.Length; eIdx++)
        {
            var off = offsets[eIdx];
            var pts = new Vec3[n];
            for (var i = 0; i < n; i++) pts[i] = verts[i] + miters[i] * off;
            var pl = Polyline(pts, closed).Contours;
            if (elemList[eIdx].Argb is { } elemArgb)
                strokeGroups.Add(new(pl) { Argb = elemArgb });
            else
                contours.AddRange(pl);
        }
        var sortedOffs = offsets.OrderBy(o => o).ToArray();
        var lo = sortedOffs[0];
        var hi = sortedOffs[^1];
        if (HasFlag("DisplayJoints", 2) && offsets.Length >= 2)
        {
            var startI = closed ? 0 : 1;
            var endI = closed ? n : n - 1;
            for (var i = startI; i < endI; i++)
                contours.Add(new([new LineCurve(verts[i] + miters[i] * lo, verts[i] + miters[i] * hi)], false));
        }
        if (!closed && offsets.Length >= 2)
        {
            void AddArcCap(Vec3 v, Vec3 m, Vec3 tangentOut, double oa, double ob)
            {
                var pa = v + m * oa;
                var pb = v + m * ob;
                var mid = (pa + pb) * 0.5;
                var radVec = pb - mid;
                var r = radVec.Length;
                var tLen = tangentOut.Length;
                if (r > 1e-6 && tLen > 1e-12)
                    contours.Add(new([new EllipseCurve(mid, radVec, (tangentOut / tLen) * r, 0, Math.PI)], false));
            }
            var noStart = entity["NoStartCaps"].Boolean();
            var noEnd = entity["NoEndCaps"].Boolean();
            var hasStartArc = HasFlag("StartRoundCap", 64) || HasFlag("StartInnerArcsCap", 32);
            var hasEndArc = HasFlag("EndRoundCap", 1024) || HasFlag("EndInnerArcsCap", 512);
            if (!noStart && (HasFlag("StartSquareCap", 16) || !hasStartArc))
                contours.Add(new([new LineCurve(verts[0] + miters[0] * lo, verts[0] + miters[0] * hi)], false));
            if (!noEnd && (HasFlag("EndSquareCap", 256) || !hasEndArc))
                contours.Add(new([new LineCurve(verts[n - 1] + miters[n - 1] * lo, verts[n - 1] + miters[n - 1] * hi)], false));
            var startOut = verts[0] - verts[1];
            var endOut = verts[n - 1] - verts[n - 2];
            if (!noStart && HasFlag("StartRoundCap", 64))
                AddArcCap(verts[0], miters[0], startOut, lo, hi);
            if (!noStart && HasFlag("StartInnerArcsCap", 32) && sortedOffs.Length >= 4)
                for (var p = 1; p < sortedOffs.Length / 2; p++)
                    AddArcCap(verts[0], miters[0], startOut, sortedOffs[p], sortedOffs[sortedOffs.Length - 1 - p]);
            if (!noEnd && HasFlag("EndRoundCap", 1024))
                AddArcCap(verts[n - 1], miters[n - 1], endOut, lo, hi);
            if (!noEnd && HasFlag("EndInnerArcsCap", 512) && sortedOffs.Length >= 4)
                for (var p = 1; p < sortedOffs.Length / 2; p++)
                    AddArcCap(verts[n - 1], miters[n - 1], endOut, sortedOffs[p], sortedOffs[sortedOffs.Length - 1 - p]);
        }

        var regions = ImmutableArray<CadRegion>.Empty;
        if (HasFlag("Fill", 1) && offsets.Length >= 2)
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
        return new(contours.ToImmutable()) { Regions = regions, Strokes = strokeGroups.ToImmutable() };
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
                    var mod = MapMaterialCondition(tv["MaterialCondition"].Text);
                    cells.Add(prefix + val + mod);
                }
            }
            foreach (var datName in new[] { "Datum1", "Datum2", "Datum3" })
            {
                var dv = e[datName];
                if (!dv.Exists) continue;
                var val = dv["Value"].Text;
                if (!string.IsNullOrWhiteSpace(val))
                    cells.Add(val + MapMaterialCondition(dv["MaterialCondition"].Text));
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

    private static string MapMaterialCondition(string name) => name switch
    {
        "Maximum" or "MaximumMaterialCondition" => "Ⓜ",
        "Least" or "LeastMaterialCondition" => "Ⓛ",
        "RegardlessOfFeatureSize" => "Ⓢ",
        _ => string.Empty
    };

    private static CadGeometry ProjectMultiLeader(ShadowReader entity, Affine3 basis)
    {
        var context = entity["Context"];
        if (!context.Exists) return CadGeometry.Empty;
        var props = entity["Properties"];
        var arrowSize = Math.Max(0, props["ArrowheadSize"].Number(props["ArrowSize"].Number(2.5)));
        var isSplineLeader = string.Equals(props["LeaderType"].Text, "Spline", StringComparison.OrdinalIgnoreCase);
        var landingGap = Math.Max(0, props["LandingGap"].Number(0));
        var contours = ImmutableArray.CreateBuilder<CadContour>();
        var regions = ImmutableArray.CreateBuilder<CadRegion>();
        var doglegSign = 1.0;

        foreach (var node in context["Leaders"].Items)
        {
            var landing = node["LastLeaderPoint"].Vector();
            var dogleg = node["DoglegVector"].Vector(Vec3.UnitX);
            var dogLen = node["DoglegLength"].Number(0);
            if (Math.Abs(dogLen) > 1e-6 && dogleg.Length > 1e-12)
            {
                var dUnit = dogleg / dogleg.Length;
                if (dUnit.X < -1e-6) doglegSign = -1.0;
                var dEnd = landing + dUnit * dogLen;
                contours.Add(new([new LineCurve(landing, dEnd)], false));
            }
            foreach (var line in node["Lines"].Items)
            {
                var pts = line["Vertices"].Items.Select(v => v.Vector()).ToList();
                if (pts.Count == 0) continue;
                if (Vec3.Distance(pts[^1], landing) > 1e-6) pts.Add(landing);
                if (isSplineLeader && pts.Count >= 3)
                {
                    var deg = Math.Min(3, pts.Count - 1);
                    var np = pts.Count;
                    var m = np + deg + 1;
                    var knots = ImmutableArray.CreateBuilder<double>(m);
                    for (var i = 0; i < m; i++)
                    {
                        if (i <= deg) knots.Add(0);
                        else if (i >= np) knots.Add(1);
                        else knots.Add((double)(i - deg) / (np - deg));
                    }
                    var weights = Enumerable.Repeat(1.0, np).ToImmutableArray();
                    contours.Add(new([new NurbsCurve(pts.ToImmutableArray(), weights, knots.ToImmutable(), deg, false)], false));
                }
                else if (pts.Count >= 2)
                {
                    contours.AddRange(Polyline(pts, false).Contours);
                }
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

        var tPos = mtext["Position"].Vector() + (landingGap > 1e-6 ? basis.X * (doglegSign * landingGap) : Vec3.Zero);
        var tH = Math.Max(0.25, context["TextHeight"].Number(2.5));
        var tW = Math.Max(0, mtext["Width"].Number(0));
        var rot = mtext["Rotation"].Number(0);
        var tf = basis * Affine3.RotateZ(rot);
        var align = doglegSign < 0 ? "MiddleRight" : "MiddleLeft";
        var cadText = new CadText(txt, tPos, tf.X, tf.Y, tH, "sans-serif", align, true, tW);
        if (!hasLines) return new([], Text: cadText);

        var comps = ImmutableArray.CreateBuilder<CadComponent>(2);
        comps.Add(new("leaders", new(contours.ToImmutable()) { Regions = regions.ToImmutable() }));
        comps.Add(new("mtext", new([], Text: cadText)));
        return new([]) { Components = comps.ToImmutable() };
    }

    private static CadGeometry ProjectLight(ShadowReader entity)
    {
        var pos = entity["Position"].Vector();
        var target = entity["Target"].Vector(pos);
        const double r = 2.0;
        var contours = ImmutableArray.CreateBuilder<CadContour>(4);
        contours.Add(new([new EllipseCurve(pos, new(r, 0), new(0, r), 0, Math.Tau)], true));
        contours.Add(new([new LineCurve(pos - new Vec3(r * 1.5, 0), pos + new Vec3(r * 1.5, 0))], false));
        contours.Add(new([new LineCurve(pos - new Vec3(0, r * 1.5), pos + new Vec3(0, r * 1.5))], false));
        if (Vec3.Distance(pos, target) > 1e-6)
            contours.Add(new([new LineCurve(pos, target)], false));
        return new(contours.ToImmutable());
    }

    private static CadGeometry ProjectSection(ShadowReader entity)
    {
        var verts = entity["Vertices"].Items.Select(v => v.Vector()).ToArray();
        if (verts.Length < 2) verts = entity["Vertexes"].Items.Select(v => v.Vector()).ToArray();
        return verts.Length >= 2 ? Polyline(verts, false) : CadGeometry.Empty;
    }

    private static CadGeometry ProjectStoredTable(ShadowReader entity, Affine3 basis)
    {
        var grid = entity["Grid"];
        var rowHeightsSrc = grid.Exists && grid["RowHeights"].Exists ? grid["RowHeights"] : entity["RowHeights"];
        var colWidthsSrc = grid.Exists && grid["ColumnWidths"].Exists ? grid["ColumnWidths"] : entity["ColumnWidths"];
        var rowHeights = rowHeightsSrc.Items.Select(r => Math.Max(0.5, r.Number(5.0))).ToArray();
        var colWidths = colWidthsSrc.Items.Select(c => Math.Max(1.0, c.Number(20.0))).ToArray();
        if (rowHeights.Length == 0 || colWidths.Length == 0) return CadGeometry.Empty;

        var nRows = rowHeights.Length;
        var nCols = colWidths.Length;
        var pos = entity["Position"].Vector();
        var hDirRaw = entity["HorizontalDirection"].Vector();
        var xDir = hDirRaw.Length > 1e-9 ? hDirRaw / hDirRaw.Length : basis.X;
        var yRaw = Vec3.Cross(basis.Z, xDir);
        var yDir = yRaw.Length > 1e-9 ? yRaw / yRaw.Length : basis.Y;

        var rowOffsets = new double[nRows + 1];
        for (var r = 0; r < nRows; r++) rowOffsets[r + 1] = rowOffsets[r] + rowHeights[r];
        var colOffsets = new double[nCols + 1];
        for (var c = 0; c < nCols; c++) colOffsets[c + 1] = colOffsets[c] + colWidths[c];

        // Index cells by (row, col), supporting both sparse cells with explicit Row/Column and dense row-major cells.
        var cellsArr = (grid.Exists && grid["Cells"].Exists ? grid["Cells"] : entity["Cells"]).Items.ToImmutableArray();
        var cellMap = new Dictionary<(int Row, int Col), ShadowReader>(cellsArr.Length);
        for (var i = 0; i < cellsArr.Length; i++)
        {
            var cell = cellsArr[i];
            var hasExplicit = cell["Row"].Exists && cell["Column"].Exists;
            var r = hasExplicit ? (int)Math.Round(cell["Row"].Number(0)) : i / nCols;
            var c = hasExplicit ? (int)Math.Round(cell["Column"].Number(0)) : i % nCols;
            if (r >= 0 && r < nRows && c >= 0 && c < nCols)
                cellMap[(r, c)] = cell;
        }

        // Track merged regions so interior borders and covered cells are skipped.
        var covered = new bool[nRows, nCols];
        var spans = new Dictionary<(int Row, int Col), (int RowSpan, int ColSpan)>();
        foreach (var kv in cellMap)
        {
            var (r, c) = kv.Key;
            var cell = kv.Value;
            var rs = Math.Clamp((int)Math.Round(cell["RowSpan"].Number(1)), 1, nRows - r);
            var cs = Math.Clamp((int)Math.Round(cell["ColumnSpan"].Number(1)), 1, nCols - c);
            if (rs > 1 || cs > 1)
            {
                spans[(r, c)] = (rs, cs);
                for (var dr = 0; dr < rs; dr++)
                    for (var dc = 0; dc < cs; dc++)
                        if (dr > 0 || dc > 0) covered[r + dr, c + dc] = true;
            }
        }

        var contours = ImmutableArray.CreateBuilder<CadContour>();
        var bgRegions = ImmutableArray.CreateBuilder<CadRegion>();
        var components = ImmutableArray.CreateBuilder<CadComponent>();
        var cellIdx = 0;

        for (var r = 0; r < nRows; r++)
        {
            for (var c = 0; c < nCols; c++)
            {
                if (covered[r, c]) continue;
                var (rs, cs) = spans.TryGetValue((r, c), out var sp) ? sp : (1, 1);
                var x0 = colOffsets[c];
                var x1 = colOffsets[c + cs];
                var y0 = rowOffsets[r];
                var y1 = rowOffsets[r + rs];
                var tl = pos + xDir * x0 - yDir * y0;
                var tr = pos + xDir * x1 - yDir * y0;
                var br = pos + xDir * x1 - yDir * y1;
                var bl = pos + xDir * x0 - yDir * y1;

                var hasCell = cellMap.TryGetValue((r, c), out var cell);
                var bTop = !hasCell || cell["BorderTop"].Boolean(true);
                var bRight = !hasCell || cell["BorderRight"].Boolean(true);
                var bBottom = !hasCell || cell["BorderBottom"].Boolean(true);
                var bLeft = !hasCell || cell["BorderLeft"].Boolean(true);
                if (bTop) contours.Add(new([new LineCurve(tl, tr)], false));
                if (bRight) contours.Add(new([new LineCurve(tr, br)], false));
                if (bBottom) contours.Add(new([new LineCurve(br, bl)], false));
                if (bLeft) contours.Add(new([new LineCurve(bl, tl)], false));

                if (hasCell && cell["BackgroundColorArgb"].Exists)
                {
                    var bgArgb = (uint)cell["BackgroundColorArgb"].Number(0);
                    if (bgArgb != 0)
                    {
                        bgRegions.Add(new([new([
                            new LineCurve(tl, tr), new LineCurve(tr, br),
                            new LineCurve(br, bl), new LineCurve(bl, tl)
                        ], true)], CadFillRule.EvenOdd) { Argb = bgArgb });
                    }
                }

                if (hasCell)
                {
                    var lit = cell["LiteralValue"].Exists ? cell["LiteralValue"].Text : cell["Text"].Text;
                    if (!string.IsNullOrWhiteSpace(lit))
                    {
                        var cellW = x1 - x0;
                        var cellH = y1 - y0;
                        var th = Math.Clamp(cellH * 0.45, 0.25, cellH * 0.8);
                        var pad = Math.Min(cellW, cellH) * 0.1;
                        var (alignStr, ox, oy) = ResolveTableCellAlignment(cell["Alignment"], x0, x1, y0, y1, pad);
                        var origin = pos + xDir * ox - yDir * oy;
                        var ct = new CadText(lit, origin, xDir, yDir, th, "sans-serif", alignStr, true, Math.Max(0.1, cellW - 2 * pad));
                        components.Add(new($"cell-{cellIdx++}", new([], Text: ct)));
                    }
                }
            }
        }
        components.Insert(0, new("grid", new(contours.ToImmutable()) { Regions = bgRegions.ToImmutable() }));
        return components.Count == 1 ? components[0].Geometry : new([]) { Components = components.ToImmutable() };
    }

    private static (string Alignment, double X, double Y) ResolveTableCellAlignment(
        ShadowReader alignField, double x0, double x1, double y0, double y1, double pad)
    {
        var cx = (x0 + x1) * 0.5;
        var cy = (y0 + y1) * 0.5;
        if (!alignField.Exists) return ("MiddleCenter", cx, cy);
        var code = (int)Math.Round(alignField.Number(5));
        return code switch
        {
            1 => ("TopLeft", x0 + pad, y0 + pad),
            2 => ("TopCenter", cx, y0 + pad),
            3 => ("TopRight", x1 - pad, y0 + pad),
            4 => ("MiddleLeft", x0 + pad, cy),
            6 => ("MiddleRight", x1 - pad, cy),
            7 => ("BottomLeft", x0 + pad, y1 - pad),
            8 => ("BottomCenter", cx, y1 - pad),
            9 => ("BottomRight", x1 - pad, y1 - pad),
            _ => ("MiddleCenter", cx, cy),
        };
    }

    private static (ImmutableArray<CadRegion> Regions, ImmutableArray<CadContour> FrameContours) BuildMTextBackgroundAndFrame(
        ShadowReader entity, CadText t, bool hasBackground)
    {
        if (string.IsNullOrWhiteSpace(t.Content)) return ([], []);
        var bg = entity["BackgroundFill"];
        var flagsText = bg["Flags"].Text;
        var flagsInt = int.TryParse(flagsText, NumberStyles.Integer, CultureInfo.InvariantCulture, out var fi) ? fi : 0;
        var hasTextFrame = flagsText.Contains("TextFrame", StringComparison.OrdinalIgnoreCase)
            || (flagsInt & 16) != 0
            || entity["TextFrame"].Boolean();
        if (!hasBackground && !hasTextFrame) return ([], []);

        var borderFactor = Math.Clamp(bg["ScaleFactor"].Number(1.5), 1.0, 5.0);
        var stripped = t.Multiline ? StripMTextCodes(t.Content) : t.Content;
        var lines = stripped.Split('\n');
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
        var boxContour = new CadContour([new LineCurve(p0, p1), new LineCurve(p1, p2), new LineCurve(p2, p3), new LineCurve(p3, p0)], true);

        ImmutableArray<CadRegion> regions = [];
        if (hasBackground)
        {
            var useCanvas = flagsText.Contains("UseBackgroundColor", StringComparison.OrdinalIgnoreCase)
                || flagsText.Contains("UseDrawingWindowColor", StringComparison.OrdinalIgnoreCase)
                || (flagsInt & 2) != 0;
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
            regions = [new([boxContour], CadFillRule.EvenOdd) { Argb = bgArgb }];
        }
        ImmutableArray<CadContour> frames = hasTextFrame ? [boxContour] : [];
        return (regions, frames);
    }

    private static string StripMTextCodes(string input)
    {
        var sb = new System.Text.StringBuilder(input.Length);
        for (var i = 0; i < input.Length; )
        {
            var ch = input[i];
            if (ch is '{' or '}') { i++; continue; }
            if (ch == '\\' && i + 1 < input.Length)
            {
                var next = input[i + 1];
                if (next is 'P' or 'p' or 'N') { sb.Append('\n'); i += 2; continue; }
                if (next == '~') { sb.Append(' '); i += 2; continue; }
                if (next is '\\' or '{' or '}') { sb.Append(next); i += 2; continue; }
                if (next is 'L' or 'l' or 'O' or 'o' or 'K' or 'k') { i += 2; continue; }
                if ("CcFfHhTtQqWwAaSs".IndexOf(next) >= 0)
                {
                    i += 2;
                    while (i < input.Length && input[i] != ';')
                    {
                        if (next is 'S' or 's') sb.Append(input[i]);
                        i++;
                    }
                    if (i < input.Length && input[i] == ';') i++;
                    continue;
                }
                sb.Append(next); i += 2; continue;
            }
            sb.Append(ch); i++;
        }
        return sb.ToString();
    }

    /// <summary>Full 255-color ACI RGB lookup table (indices 0..255).</summary>
    private static readonly uint[] AciPaletteArgb =
    [
        0xffffffffu, 0xffff0000u, 0xffffff00u, 0xff00ff00u, 0xff00ffffu, 0xff0000ffu, 0xffff00ffu, 0xffffffffu,
        0xff808080u, 0xffc0c0c0u, 0xffff0000u, 0xffff7f7fu, 0xffa50000u, 0xffa55252u, 0xff7f0000u, 0xff7f3f3fu,
        0xff4c0000u, 0xff4c2626u, 0xff260000u, 0xff261313u, 0xffff3f00u, 0xffff9f7fu, 0xffa52900u, 0xffa56752u,
        0xff7f1f00u, 0xff7f4f3fu, 0xff4c1300u, 0xff4c2f26u, 0xff260900u, 0xff261c13u, 0xffff7f00u, 0xffffbf7fu,
        0xffa55200u, 0xffa57c52u, 0xff7f3f00u, 0xff7f5f3fu, 0xff4c2600u, 0xff4c3926u, 0xff261300u, 0xff261c13u,
        0xffffbf00u, 0xffffdf7fu, 0xffa57c00u, 0xffa59152u, 0xff7f5f00u, 0xff7f6f3fu, 0xff4c3900u, 0xff4c4226u,
        0xff261c00u, 0xff262113u, 0xffffff00u, 0xffffff7fu, 0xffa5a500u, 0xffa5a552u, 0xff7f7f00u, 0xff7f7f3fu,
        0xff4c4c00u, 0xff4c4c26u, 0xff262600u, 0xff262613u, 0xffbfff00u, 0xffdfff7fu, 0xff7ca500u, 0xff91a552u,
        0xff5f7f00u, 0xff6f7f3fu, 0xff394c00u, 0xff424c26u, 0xff1c2600u, 0xff212613u, 0xff7fff00u, 0xffbfff7fu,
        0xff52a500u, 0xff7ca552u, 0xff3f7f00u, 0xff5f7f3fu, 0xff264c00u, 0xff394c26u, 0xff132600u, 0xff1c2613u,
        0xff3fff00u, 0xff9fff7fu, 0xff29a500u, 0xff67a552u, 0xff1f7f00u, 0xff4f7f3fu, 0xff134c00u, 0xff2f4c26u,
        0xff092600u, 0xff172613u, 0xff00ff00u, 0xff7dff7fu, 0xff00a500u, 0xff52a552u, 0xff007f00u, 0xff3f7f3fu,
        0xff004c00u, 0xff264c26u, 0xff002600u, 0xff132613u, 0xff00ff3fu, 0xff7fff9fu, 0xff00a529u, 0xff52a567u,
        0xff007f1fu, 0xff3f7f4fu, 0xff004c13u, 0xff264c2fu, 0xff002609u, 0xff135817u, 0xff00ff7fu, 0xff7fffbfu,
        0xff00a552u, 0xff52a57cu, 0xff007f3fu, 0xff3f7f5fu, 0xff004c26u, 0xff264c39u, 0xff002613u, 0xff13581cu,
        0xff00ffbfu, 0xff7fffdfu, 0xff00a57cu, 0xff52a591u, 0xff007f5fu, 0xff3f7f6fu, 0xff004c39u, 0xff264c42u,
        0xff00261cu, 0xff135858u, 0xff00ffffu, 0xff7fffffu, 0xff00a5a5u, 0xff52a5a5u, 0xff007f7fu, 0xff3f7f7fu,
        0xff004c4cu, 0xff264c4cu, 0xff002626u, 0xff135858u, 0xff00bfffu, 0xff7fdfffu, 0xff007ca5u, 0xff5291a5u,
        0xff005f7fu, 0xff3f6fd9u, 0xff00394cu, 0xff26427eu, 0xff001c26u, 0xff135858u, 0xff007fffu, 0xff7fbfffu,
        0xff0052a5u, 0xff527ca5u, 0xff003f7fu, 0xff3f5f7fu, 0xff00264cu, 0xff26397eu, 0xff001326u, 0xff131c58u,
        0xff003fffu, 0xff7f9fffu, 0xff0029a5u, 0xff5267a5u, 0xff001f7fu, 0xff3f4f7fu, 0xff00134cu, 0xff262f7eu,
        0xff000926u, 0xff131758u, 0xff0000ffu, 0xff7f7fffu, 0xff0000a5u, 0xff5252a5u, 0xff00007fu, 0xff3f3f7fu,
        0xff00004cu, 0xff26267eu, 0xff000026u, 0xff131358u, 0xff3f00ffu, 0xff9f7fffu, 0xff2900a5u, 0xff6752a5u,
        0xff1f007fu, 0xff4f3f7fu, 0xff13004cu, 0xff2f267eu, 0xff090026u, 0xff171358u, 0xff7f00ffu, 0xffbf7fffu,
        0xffa50052u, 0xff7c52a5u, 0xff3f007fu, 0xff5f3f7fu, 0xff26004cu, 0xff39267eu, 0xff130026u, 0xff1c1358u,
        0xffbf00ffu, 0xffdf7fffu, 0xff7c00a5u, 0xff8e52a5u, 0xff5f007fu, 0xff6f3f7fu, 0xff39004cu, 0xff42264cu,
        0xff1c0026u, 0xff581358u, 0xffff00ffu, 0xffff7fffu, 0xffa500a5u, 0xffa552a5u, 0xff7f007fu, 0xff7f3f7fu,
        0xff4c004cu, 0xff4c264cu, 0xff260026u, 0xff581358u, 0xffff00bfu, 0xffff7fdfu, 0xffa5007cu, 0xffa55291u,
        0xff7f005fu, 0xff7f3f6fu, 0xff4c0039u, 0xff4c2642u, 0xff26001cu, 0xff581358u, 0xffff007fu, 0xffff7fbfu,
        0xffa50052u, 0xffa5527cu, 0xff7f003fu, 0xff7f3f5fu, 0xff4c0026u, 0xff4c2639u, 0xff260013u, 0xff58131cu,
        0xffff003fu, 0xffff7f9fu, 0xffa50029u, 0xffa55267u, 0xff7f001fu, 0xff7f3f4fu, 0xff4c0013u, 0xff4c262fu,
        0xff260009u, 0xff581317u, 0xff000000u, 0xff656565u, 0xff666666u, 0xff999999u, 0xffccccccu, 0xffffffffu,
    ];

    private static uint ResolveBasicAciArgb(int index) =>
        index is >= 1 and <= 255 ? AciPaletteArgb[index] : 0xff28303au;
}
