using System.Collections.Immutable;

namespace netDxf.Shadow.Geometry;

/// <summary>Projects DXF semantic entities without a dependency on netDxf or native geometry.</summary>
public sealed partial class StandardEntityProjector : IEntityProjector
{
    private const double Degrees = Math.PI / 180;
    public bool TryProject(ShadowReader entity, out CadGeometry geometry, out string? diagnostic)
    {
        geometry = CadGeometry.Empty;
        diagnostic = null;
        var basis = Affine3.ObjectCoordinates(entity["Normal"].Vector(Vec3.UnitZ));
        switch (entity.Type)
        {
            case "Polyline2D": geometry = ProjectPolyline(entity, basis, out diagnostic); return true;
            case "Hatch": geometry = ProjectHatch(entity, basis, out diagnostic); return true;
            case "Image": geometry = ProjectImage(entity, basis); return true;
            case "Ole2Frame":
            {
                var preview = entity["$oleRasterPreview"];
                if (preview.Exists)
                {
                    var corners = preview["Corners"].Items.Select(p => p.Vector()).ToImmutableArray();
                    if (corners.Length != 4 || corners.Any(p => !double.IsFinite(p.X) || !double.IsFinite(p.Y) || !double.IsFinite(p.Z)))
                        throw new ArgumentException("Stored OLE preview requires four finite corners.");
                    geometry = new([], Image: new(preview["Reference"].Text, corners));
                    return true;
                }
                var ul = entity["UpperLeftCorner"].Vector();
                var lr = entity["LowerRightCorner"].Vector();
                if (ul.IsFinite && lr.IsFinite && Vec3.Distance(ul, lr) > 1e-9)
                {
                    var p0 = new Vec3(ul.X, lr.Y, ul.Z);
                    var p1 = new Vec3(lr.X, lr.Y, lr.Z);
                    var p2 = new Vec3(lr.X, ul.Y, lr.Z);
                    var p3 = new Vec3(ul.X, ul.Y, ul.Z);
                    geometry = new([
                        new([new LineCurve(p0, p1), new LineCurve(p1, p2), new LineCurve(p2, p3), new LineCurve(p3, p0)], true),
                        new([new LineCurve(p0, p2)], false),
                        new([new LineCurve(p1, p3)], false)
                    ]);
                    diagnostic = "OLE2FRAME raster preview is unavailable; projecting bounding frame.";
                    return true;
                }
                return false;
            }
            case "Line": geometry = Curve(new LineCurve(entity["StartPoint"].Vector(), entity["EndPoint"].Vector())); return true;
            case "Point":
                geometry = ProjectPoint(entity, basis); return true;
            case "Ray":
            case "XLine":
                geometry = ProjectRayOrXLine(entity, entity.Type == "XLine"); return true;
            case "Wipeout":
                geometry = ProjectWipeout(entity, basis); return true;
            case "Underlay":
            case "PdfUnderlay":
            case "DgnUnderlay":
            case "DwfUnderlay":
                geometry = ProjectUnderlay(entity, basis); return true;
            case "MLine":
                geometry = ProjectMLine(entity, basis); return true;
            case "Tolerance":
                geometry = ProjectTolerance(entity, basis); return true;
            case "MultiLeader":
            case "MLeader":
                geometry = ProjectMultiLeader(entity, basis); return true;
            case "PolygonMesh":
                geometry = ProjectPolygonMesh(entity); return true;
            case "StoredTable":
            case "Table":
                geometry = ProjectStoredTable(entity, basis); return !geometry.Contours.IsDefaultOrEmpty || geometry.Text is not null || !geometry.Components.IsDefaultOrEmpty;
            case "Circle":
            case "Arc":
                var radius = entity["Radius"].Number();
                if (!(radius > 0)) throw new ArgumentException("Circle/arc radius must be positive.");
                var start = entity.Type == "Circle" ? 0 : entity["StartAngle"].Number() * Degrees;
                var sweep = entity.Type == "Circle" ? Math.Tau : PositiveSweep(start, entity["EndAngle"].Number() * Degrees);
                geometry = Curve(new EllipseCurve(entity["Center"].Vector(), basis.X * radius, basis.Y * radius, start, sweep)); return true;
            case "Ellipse":
                var rotated = basis * Affine3.RotateZ(entity["Rotation"].Number() * Degrees);
                var major = entity["MajorAxis"].Number() / 2;
                var minor = entity["MinorAxis"].Number() / 2;
                if (!(major > 0 && minor > 0)) throw new ArgumentException("Ellipse axes must be positive.");
                double Parameter(double degrees) { var a = degrees * Degrees; return Math.Atan2(major * Math.Sin(a), minor * Math.Cos(a)); }
                var ellipseStart = Parameter(entity["StartAngle"].Number());
                var ellipseSweep = entity["IsFullEllipse"].Boolean() || Math.Abs(entity["EndAngle"].Number() - entity["StartAngle"].Number()) >= 360 - 1e-9
                    ? Math.Tau : PositiveSweep(ellipseStart, Parameter(entity["EndAngle"].Number()));
                geometry = Curve(new EllipseCurve(entity["Center"].Vector(), rotated.X * major, rotated.Y * minor, ellipseStart, ellipseSweep)); return true;
            case "Polyline3D":
                var vertices3 = entity["Vertexes"].Items.Select(Position).ToArray();
                geometry = Polyline(vertices3, entity["IsClosed"].Boolean()); return true;
            case "Leader":
                geometry = ProjectLeader(entity, basis); return true;
            case "Spline":
            case "Helix":
                var controls = entity["ControlPoints"].Items.Select(v => v.Vector()).ToImmutableArray();
                var weights = entity["Weights"].Items.Select(v => v.Number(1)).ToImmutableArray();
                var knots = entity["Knots"].Items.Select(v => v.Number()).ToImmutableArray();
                var degree = (int)entity["Degree"].Number(3);
                var periodic = entity["IsClosedPeriodic"].Boolean();
                if (controls.IsDefaultOrEmpty)
                {
                    if (entity.Type == "Helix")
                    {
                        geometry = ProjectHelixFallback(entity);
                        return true;
                    }
                    var fits = entity["FitPoints"].Items.Select(v => v.Vector()).ToArray();
                    if (fits.Length < 2) { geometry = CadGeometry.Empty; return true; }
                    if (fits.Length == 2) { geometry = Curve(new LineCurve(fits[0], fits[1])); return true; }
                    geometry = Curve(InterpolateCubicSpline(fits, entity["IsClosed"].Boolean())); return true;
                }
                if (periodic && !entity["HasExplicitPeriodicControlPoints"].Boolean())
                {
                    if (controls.Length < degree) throw new ArgumentException("Insufficient periodic spline controls.");
                    if (weights.IsDefaultOrEmpty) weights = Enumerable.Repeat(1.0, controls.Length).ToImmutableArray();
                    controls = controls.TakeLast(degree).Concat(controls).ToImmutableArray();
                    weights = weights.TakeLast(degree).Concat(weights).ToImmutableArray();
                }
                geometry = Curve(new NurbsCurve(controls, weights, knots, degree, periodic || entity["IsClosed"].Boolean())); return true;
            case "Text":
            case "MText":
            case "Attribute":
            case "AttributeDefinition":
            {
                var source = CadTextProjection.ReadDisplay(entity);
                geometry = entity.Type == "MText"
                    ? ProjectMTextWithColumns(entity, source)
                    : ProjectSingleText(entity, source);
                var issues = new List<string>();
                if (source.Style["FontFile"].Text.EndsWith(".shx", StringComparison.OrdinalIgnoreCase)) issues.Add("SHX text requires an external font projector; the default backend substitutes a system font.");
                if (source.DrawingDirection == 3 || source.DrawingDirection == 5 && source.Style["IsVertical"].Boolean()) issues.Add("Vertical text requires an external vertical-font projector.");
                diagnostic = issues.Count == 0 ? null : string.Join(" ", issues);
                return true;
            }
            case "Light":
                geometry = ProjectLight(entity); return true;
            case "Section":
                geometry = ProjectSection(entity); return !geometry.Contours.IsDefaultOrEmpty;
            case "Shape":
                geometry = ProjectShapeFallback(entity, basis);
                diagnostic = "SHX shape definition is unavailable; projecting fallback marker.";
                return true;
            case "Face3D":
            {
                var face3d = new[] { entity["FirstVertex"].Vector(), entity["SecondVertex"].Vector(), entity["ThirdVertex"].Vector(), entity["FourthVertex"].Vector() };
                var flags = ParseFace3DEdgeFlags(entity["EdgeFlags"]);
                var edgeContours = ImmutableArray.CreateBuilder<CadContour>();
                for (var i = 0; i < 4; i++)
                {
                    if ((flags & (1 << i)) != 0) continue;
                    var a = face3d[i];
                    var b = face3d[(i + 1) % 4];
                    if ((a - b).Length <= 1e-9) continue;
                    edgeContours.Add(new([new LineCurve(a, b)], false));
                }
                geometry = new(edgeContours.ToImmutable(), false); return true;
            }
            case "Solid":
            case "Trace":
                var face = new[] { entity["FirstVertex"].Vector(), entity["SecondVertex"].Vector(), entity["ThirdVertex"].Vector(), entity["FourthVertex"].Vector() };
                (face[2], face[3]) = (face[3], face[2]);
                face = face.Select(v => basis.Point(v with { Z = entity["Elevation"].Number(v.Z) })).ToArray();
                geometry = Polyline(face, true) with { Filled = true }; return true;
            case "Mesh":
            case "PolyfaceMesh":
            {
                var meshVertices = entity["Vertexes"].Items.Select(Position).ToArray();
                var contours = ImmutableArray.CreateBuilder<CadContour>();
                Dictionary<uint, ImmutableArray<CadContour>.Builder>? coloredFaces = null;
                var isPolyface = entity.Type == "PolyfaceMesh";
                var entityLayerName = entity["Layer"]["Name"].Text;
                foreach (var f in entity["Faces"].Items)
                {
                    uint? faceArgb = null;
                    if (isPolyface)
                    {
                        var fLayer = f["Layer"];
                        if (fLayer.Exists)
                        {
                            if (!fLayer["IsVisible"].Boolean(true) || fLayer["IsFrozen"].Boolean(false))
                                continue;
                        }
                        var fColor = f["Color"];
                        if (fColor.Exists && !fColor["IsByLayer"].Boolean() && !fColor["IsByBlock"].Boolean())
                        {
                            faceArgb = ResolveShadowColorArgb(fColor);
                        }
                        else if (fLayer.Exists)
                        {
                            var fLayerName = fLayer["Name"].Text;
                            if (!string.IsNullOrEmpty(fLayerName) && !string.Equals(fLayerName, entityLayerName, StringComparison.OrdinalIgnoreCase))
                            {
                                var flColor = fLayer["Color"];
                                if (flColor.Exists) faceArgb = ResolveShadowColorArgb(flColor);
                            }
                        }
                    }

                    var target = contours;
                    if (faceArgb is { } overrideArgb)
                    {
                        coloredFaces ??= new Dictionary<uint, ImmutableArray<CadContour>.Builder>();
                        if (!coloredFaces.TryGetValue(overrideArgb, out target))
                        {
                            target = ImmutableArray.CreateBuilder<CadContour>();
                            coloredFaces[overrideArgb] = target;
                        }
                    }

                    var rawIndices = (f["VertexIndexes"].Exists ? f["VertexIndexes"].Items : f.Items).Select(v => (int)v.Number()).ToArray();
                    if (isPolyface && rawIndices.Any(idx => idx < 0))
                    {
                        var resolved = rawIndices
                            .Select(idx => (Visible: idx > 0, Index: Math.Abs(idx) - 1))
                            .Where(item => item.Index >= 0 && item.Index < meshVertices.Length)
                            .ToArray();
                        for (var i = 0; i < resolved.Length; i++)
                        {
                            if (!resolved[i].Visible) continue;
                            var a = meshVertices[resolved[i].Index];
                            var b = meshVertices[resolved[(i + 1) % resolved.Length].Index];
                            if ((a - b).Length > 1e-9) target.Add(new([new LineCurve(a, b)], false));
                        }
                    }
                    else
                    {
                        var points = rawIndices.Select(index => isPolyface ? Math.Abs(index) - 1 : index)
                            .Where(index => index >= 0 && index < meshVertices.Length).Select(index => meshVertices[index]).ToArray();
                        if (points.Length >= 3) target.AddRange(Polyline(points, true).Contours);
                    }
                }
                var strokeGroups = ImmutableArray<CadStrokeGroup>.Empty;
                if (coloredFaces is { Count: > 0 })
                {
                    var sb = ImmutableArray.CreateBuilder<CadStrokeGroup>(coloredFaces.Count);
                    foreach (var kv in coloredFaces)
                    {
                        if (kv.Value.Count > 0) sb.Add(new(kv.Value.ToImmutable(), kv.Key));
                    }
                    strokeGroups = sb.ToImmutable();
                }
                geometry = new(contours.ToImmutable(), false) { Strokes = strokeGroups }; return true;
            }
            default:
                if (entity.Type.EndsWith("Dimension", StringComparison.Ordinal))
                {
                    if (entity["Block"].Id is not null && entity["Block"]["Entities"].Items.Any())
                        return false;
                    geometry = ProjectDimensionFallback(entity, basis);
                    return !geometry.Components.IsDefaultOrEmpty || !geometry.Contours.IsDefaultOrEmpty || !geometry.DisplayContours.IsDefaultOrEmpty;
                }
                return false;
        }
    }

    private static int ParseFace3DEdgeFlags(ShadowReader value)
    {
        if (!value.Exists) return 0;
        var text = value.Text;
        if (string.IsNullOrWhiteSpace(text))
        {
            var numeric = value.Number(double.NaN);
            return double.IsNaN(numeric) ? 0 : (int)numeric;
        }
        if (int.TryParse(text, System.Globalization.NumberStyles.Integer, System.Globalization.CultureInfo.InvariantCulture, out var parsed))
            return parsed;
        var flags = 0;
        foreach (var token in text.Split(new[] { ',', '|', ' ' }, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (token.Equals("First", StringComparison.OrdinalIgnoreCase)) flags |= 1;
            else if (token.Equals("Second", StringComparison.OrdinalIgnoreCase)) flags |= 2;
            else if (token.Equals("Third", StringComparison.OrdinalIgnoreCase)) flags |= 4;
            else if (token.Equals("Fourth", StringComparison.OrdinalIgnoreCase)) flags |= 8;
            else if (token.Equals("All", StringComparison.OrdinalIgnoreCase)) flags |= 15;
        }
        return flags;
    }

    private static CadGeometry ProjectHelixFallback(ShadowReader entity)
    {
        var basePt = entity["AxisBasePoint"].Vector();
        var startPt = entity["StartPoint"].Vector(Vec3.UnitX);
        var axisV = entity["AxisVector"].Vector(Vec3.UnitZ);
        var axis = axisV.Length > 1e-12 ? axisV / axisV.Length : Vec3.UnitZ;
        var turns = Math.Max(0.05, Math.Abs(entity["Turns"].Number(1.0)));
        var turnH = entity["TurnHeight"].Number(0.0);
        var totalH = entity["Height"].Number(turns * turnH);
        var handed = string.Equals(entity["Handedness"].Text, "Clockwise", StringComparison.OrdinalIgnoreCase) ? -1.0 : 1.0;
        var radial0 = startPt - basePt;
        var r0Vec = radial0 - axis * Vec3.Dot(radial0, axis);
        var baseR = Math.Max(r0Vec.Length, Math.Abs(entity["BaseRadius"].Number(1.0)));
        var topR = Math.Abs(entity["TopRadius"].Number(baseR));
        var uDir = r0Vec.Length > 1e-12 ? r0Vec / r0Vec.Length : Affine3.ObjectCoordinates(axis).X;
        var vRaw = Vec3.Cross(axis, uDir);
        var vDir = vRaw.Length > 1e-12 ? vRaw / vRaw.Length : Affine3.ObjectCoordinates(axis).Y;
        var steps = Math.Clamp((int)Math.Ceiling(turns * 36.0), 16, 2048);
        var pts = new Vec3[steps + 1];
        for (var i = 0; i <= steps; i++)
        {
            var t = (double)i / steps;
            var ang = handed * t * turns * Math.Tau;
            var r = baseR + (topR - baseR) * t;
            pts[i] = basePt + (uDir * Math.Cos(ang) + vDir * Math.Sin(ang)) * r + axis * (totalH * t);
        }
        return Polyline(pts, false);
    }

    private static uint ResolveShadowColorArgb(ShadowReader color)
    {
        if (!color["UseTrueColor"].Boolean() && (int)Math.Round(color["Index"].Number(7)) == 7)
            return CadStyle.Default.Argb;
        return 0xff000000u
            | ((uint)Math.Clamp((int)Math.Round(color["R"].Number(228)), 0, 255) << 16)
            | ((uint)Math.Clamp((int)Math.Round(color["G"].Number(232)), 0, 255) << 8)
            | (uint)Math.Clamp((int)Math.Round(color["B"].Number(239)), 0, 255);
    }

    private static Vec3 Position(ShadowReader value) => value["Position"].Exists ? value["Position"].Vector() : value.Vector();
    private static CadGeometry Curve(Curve3 curve) => new([new([curve], curve.Closed)]);
    private static CadGeometry Polyline(IReadOnlyList<Vec3> points, bool closed)
    {
        var lines = ImmutableArray.CreateBuilder<Curve3>();
        for (var i = 0; i < points.Count - (closed ? 0 : 1); i++) lines.Add(new LineCurve(points[i], points[(i + 1) % points.Count]));
        return new([new(lines.ToImmutable(), closed)]);
    }
    private static double PositiveSweep(double start, double end)
    {
        var sweep = (end - start) % Math.Tau;
        return sweep <= 1e-14 ? sweep + Math.Tau : sweep;
    }
    public static Curve3 Bulge(Vec3 a, Vec3 b, double bulge)
    {
        var chord = b - a;
        var length = chord.Length;
        if (Math.Abs(bulge) < 1e-14 || length < 1e-14) return new LineCurve(a, b);
        var perpendicular = new Vec3(-chord.Y, chord.X) / length;
        var center = (a + b) / 2 + perpendicular * (length * (1 - bulge * bulge) / (4 * bulge));
        var radius = Vec3.Distance(a, center);
        return new EllipseCurve(center, Vec3.UnitX * radius, Vec3.UnitY * radius, Math.Atan2(a.Y - center.Y, a.X - center.X), 4 * Math.Atan(bulge));
    }

    /// <summary>O(N) global natural cubic B-spline interpolation through fit points using chord-length
    /// parameterization and a single-pass Thomas tridiagonal solver for X, Y, Z.</summary>
    private static Curve3 InterpolateCubicSpline(Vec3[] fitPoints, bool closed)
    {
        var ptsList = new List<Vec3>(fitPoints.Length + 1);
        foreach (var p in fitPoints)
        {
            if (ptsList.Count == 0 || Vec3.Distance(ptsList[^1], p) > 1e-9)
                ptsList.Add(p);
        }
        if (closed && ptsList.Count >= 3 && Vec3.Distance(ptsList[0], ptsList[^1]) > 1e-9)
            ptsList.Add(ptsList[0]);
        var n = ptsList.Count;
        if (n < 2) return new LineCurve(fitPoints.Length > 0 ? fitPoints[0] : Vec3.Zero, fitPoints.Length > 0 ? fitPoints[0] : Vec3.Zero);
        if (n == 2) return new LineCurve(ptsList[0], ptsList[1]);

        var t = new double[n];
        var total = 0.0;
        for (var i = 1; i < n; i++)
        {
            total += Vec3.Distance(ptsList[i - 1], ptsList[i]);
            t[i] = total;
        }
        if (total <= 1e-12) return new LineCurve(ptsList[0], ptsList[^1]);
        for (var i = 1; i < n; i++) t[i] /= total;
        t[n - 1] = 1.0;

        if (n == 3)
        {
            var u1 = Math.Clamp(t[1], 0.05, 0.95);
            var om = 1.0 - u1;
            var denom = 2.0 * om * u1;
            var mid = (ptsList[1] - ptsList[0] * (om * om) - ptsList[2] * (u1 * u1)) / denom;
            return new NurbsCurve(
                [ptsList[0], mid, ptsList[2]],
                [1.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                2, false);
        }

        // Natural cubic B-spline with n+2 control points Q[0..n+1] and clamped knots
        // U = [0, 0, 0, 0, t_1, ..., t_{n-2}, 1, 1, 1, 1] (length n + 6).
        // Q[0] = P[0], Q[n+1] = P[n-1], and Q[1..n] satisfy a strictly diagonally dominant
        // n x n tridiagonal system solved in O(N) via the Thomas algorithm.
        var numCp = n + 2;
        var knots = new double[numCp + 4];
        for (var i = 0; i < 4; i++) knots[i] = 0.0;
        for (var i = 1; i < n - 1; i++) knots[i + 3] = t[i];
        for (var i = numCp; i < numCp + 4; i++) knots[i] = 1.0;

        var sub = new double[n];
        var diag = new double[n];
        var sup = new double[n];
        var rx = new double[n];
        var ry = new double[n];
        var rz = new double[n];

        // Natural start condition C''(0) = 0: (u4 + u5) Q1 - u4 Q2 = u5 P0
        var u4 = knots[4];
        var u5 = knots[5];
        diag[0] = u4 + u5;
        sup[0] = -u4;
        rx[0] = u5 * ptsList[0].X;
        ry[0] = u5 * ptsList[0].Y;
        rz[0] = u5 * ptsList[0].Z;

        // Interior interpolation rows i = 1..n-2: N_{i,3}(t_i) Q_i + N_{i+1,3}(t_i) Q_{i+1} + N_{i+2,3}(t_i) Q_{i+2} = P_i
        Span<double> basis = stackalloc double[4];
        Span<double> left = stackalloc double[4];
        Span<double> right = stackalloc double[4];
        for (var i = 1; i < n - 1; i++)
        {
            var u = t[i];
            var span = i + 3;
            basis[0] = 1.0;
            for (var j = 1; j <= 3; j++)
            {
                left[j] = u - knots[span + 1 - j];
                right[j] = knots[span + j] - u;
                var saved = 0.0;
                for (var r = 0; r < j; r++)
                {
                    var denom = right[r + 1] + left[j - r];
                    var temp = Math.Abs(denom) > 1e-15 ? basis[r] / denom : 0.0;
                    basis[r] = saved + right[r + 1] * temp;
                    saved = left[j - r] * temp;
                }
                basis[j] = saved;
            }
            sub[i] = basis[0];
            diag[i] = basis[1];
            sup[i] = basis[2];
            rx[i] = ptsList[i].X;
            ry[i] = ptsList[i].Y;
            rz[i] = ptsList[i].Z;
        }

        // Natural end condition C''(1) = 0: -(1 - u_{n+1}) Q_{n-1} + ((1 - u_{n+1}) + (1 - u_n)) Q_n = (1 - u_n) P_{n-1}
        var d1 = 1.0 - knots[n + 1];
        var d2 = 1.0 - knots[n];
        sub[n - 1] = -d1;
        diag[n - 1] = d1 + d2;
        rx[n - 1] = d2 * ptsList[n - 1].X;
        ry[n - 1] = d2 * ptsList[n - 1].Y;
        rz[n - 1] = d2 * ptsList[n - 1].Z;

        // Forward sweep (Thomas algorithm, single pass for X, Y, Z)
        for (var i = 1; i < n; i++)
        {
            var denom = diag[i - 1];
            if (Math.Abs(denom) < 1e-15)
            {
                var fallbackKnots = new double[n + 4];
                for (var k = n; k < n + 4; k++) fallbackKnots[k] = 1.0;
                for (var j = 1; j < n - 3; j++) fallbackKnots[j + 3] = (t[j] + t[j + 1] + t[j + 2]) / 3.0;
                return new NurbsCurve(ptsList.ToImmutableArray(), Enumerable.Repeat(1.0, n).ToImmutableArray(),
                    fallbackKnots.ToImmutableArray(), 3, false);
            }
            var factor = sub[i] / denom;
            diag[i] -= factor * sup[i - 1];
            rx[i] -= factor * rx[i - 1];
            ry[i] -= factor * ry[i - 1];
            rz[i] -= factor * rz[i - 1];
        }
        if (Math.Abs(diag[n - 1]) < 1e-15)
        {
            var fallbackKnots = new double[n + 4];
            for (var k = n; k < n + 4; k++) fallbackKnots[k] = 1.0;
            for (var j = 1; j < n - 3; j++) fallbackKnots[j + 3] = (t[j] + t[j + 1] + t[j + 2]) / 3.0;
            return new NurbsCurve(ptsList.ToImmutableArray(), Enumerable.Repeat(1.0, n).ToImmutableArray(),
                fallbackKnots.ToImmutableArray(), 3, false);
        }

        // Back substitution
        var cps = new Vec3[numCp];
        cps[0] = ptsList[0];
        cps[numCp - 1] = ptsList[n - 1];
        var lastD = diag[n - 1];
        cps[n] = new Vec3(rx[n - 1] / lastD, ry[n - 1] / lastD, rz[n - 1] / lastD);
        for (var i = n - 2; i >= 0; i--)
        {
            var s = sup[i];
            var next = cps[i + 2];
            var d = diag[i];
            cps[i + 1] = new Vec3((rx[i] - s * next.X) / d, (ry[i] - s * next.Y) / d, (rz[i] - s * next.Z) / d);
        }

        return new NurbsCurve(cps.ToImmutableArray(), Enumerable.Repeat(1.0, numCp).ToImmutableArray(),
            knots.ToImmutableArray(), 3, false);
    }
}
