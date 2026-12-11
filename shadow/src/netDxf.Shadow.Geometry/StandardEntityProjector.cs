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
                var preview = entity["$oleRasterPreview"];
                if (!preview.Exists) return false;
                var corners = preview["Corners"].Items.Select(p => p.Vector()).ToImmutableArray();
                if (corners.Length != 4 || corners.Any(p => !double.IsFinite(p.X) || !double.IsFinite(p.Y) || !double.IsFinite(p.Z)))
                    throw new ArgumentException("Stored OLE preview requires four finite corners.");
                geometry = new([], Image: new(preview["Reference"].Text, corners)); return true;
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
                var source = CadTextProjection.ReadDisplay(entity);
                var (bgRegions, frameContours) = BuildMTextBackgroundAndFrame(entity, source.Text, source.HasBackground);
                geometry = new(frameContours, Text: source.Text) { Regions = bgRegions };
                var issues = new List<string>();
                if (source.Style["FontFile"].Text.EndsWith(".shx", StringComparison.OrdinalIgnoreCase)) issues.Add("SHX text requires an external font projector; the default backend substitutes a system font.");
                if (source.DrawingDirection == 3 || source.DrawingDirection == 5 && source.Style["IsVertical"].Boolean()) issues.Add("Vertical text requires an external vertical-font projector.");
                diagnostic = issues.Count == 0 ? null : string.Join(" ", issues);
                return true;
            case "Light":
                geometry = ProjectLight(entity); return true;
            case "Section":
                geometry = ProjectSection(entity); return !geometry.Contours.IsDefaultOrEmpty;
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
                var meshVertices = entity["Vertexes"].Items.Select(Position).ToArray();
                var contours = ImmutableArray.CreateBuilder<CadContour>();
                var isPolyface = entity.Type == "PolyfaceMesh";
                var hasInvisibleEdge = false;
                foreach (var f in entity["Faces"].Items)
                {
                    var rawIndices = (f["VertexIndexes"].Exists ? f["VertexIndexes"].Items : f.Items).Select(v => (int)v.Number()).ToArray();
                    if (isPolyface && rawIndices.Any(idx => idx < 0))
                    {
                        hasInvisibleEdge = true;
                        var resolved = rawIndices
                            .Select(idx => (Visible: idx > 0, Index: Math.Abs(idx) - 1))
                            .Where(item => item.Index >= 0 && item.Index < meshVertices.Length)
                            .ToArray();
                        for (var i = 0; i < resolved.Length; i++)
                        {
                            if (!resolved[i].Visible) continue;
                            var a = meshVertices[resolved[i].Index];
                            var b = meshVertices[resolved[(i + 1) % resolved.Length].Index];
                            if ((a - b).Length > 1e-9) contours.Add(new([new LineCurve(a, b)], false));
                        }
                    }
                    else
                    {
                        var points = rawIndices.Select(index => isPolyface ? Math.Abs(index) - 1 : index)
                            .Where(index => index >= 0 && index < meshVertices.Length).Select(index => meshVertices[index]).ToArray();
                        if (points.Length >= 3) contours.AddRange(Polyline(points, true).Contours);
                    }
                }
                geometry = new(contours.ToImmutable(), !hasInvisibleEdge); return true;
            default: return false;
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

    /// <summary>Global cubic B-spline interpolation through fit points using chord-length parameterization.</summary>
    private static Curve3 InterpolateCubicSpline(Vec3[] fitPoints, bool closed)
    {
        var pts = closed && fitPoints.Length >= 3 && Vec3.Distance(fitPoints[0], fitPoints[^1]) > 1e-9
            ? [.. fitPoints, fitPoints[0]]
            : fitPoints;
        var n = pts.Length;
        if (n < 2) return new LineCurve(Vec3.Zero, Vec3.Zero);
        if (n == 2) return new LineCurve(pts[0], pts[1]);

        var deg = Math.Min(3, n - 1);
        var t = new double[n];
        var total = 0.0;
        for (var i = 1; i < n; i++)
        {
            total += Vec3.Distance(pts[i - 1], pts[i]);
            t[i] = total;
        }
        if (total <= 1e-12)
        {
            for (var i = 1; i < n; i++) t[i] = (double)i / (n - 1);
        }
        else
        {
            for (var i = 1; i < n; i++) t[i] /= total;
            t[n - 1] = 1.0;
        }

        var knotCount = n + deg + 1;
        var knots = new double[knotCount];
        for (var i = 0; i <= deg; i++) knots[i] = 0.0;
        for (var i = n; i < knotCount; i++) knots[i] = 1.0;
        for (var j = 1; j < n - deg; j++)
        {
            var sum = 0.0;
            for (var k = j; k < j + deg; k++) sum += t[k];
            knots[j + deg] = sum / deg;
        }

        // Build collocation matrix N_{j,deg}(t_i) and solve with Gaussian elimination with partial pivoting.
        var mat = new double[n, n];
        for (var row = 0; row < n; row++)
        {
            var u = t[row];
            var span = row == n - 1 ? n - 1 : deg;
            if (row != n - 1)
            {
                for (var s = deg; s < n; s++)
                {
                    if (u >= knots[s] && u < knots[s + 1]) { span = s; break; }
                }
            }
            var basis = new double[deg + 1];
            var left = new double[deg + 1];
            var right = new double[deg + 1];
            basis[0] = 1.0;
            for (var j = 1; j <= deg; j++)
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
            for (var j = 0; j <= deg; j++)
                mat[row, span - deg + j] = basis[j];
        }

        var rhsX = new double[n];
        var rhsY = new double[n];
        var rhsZ = new double[n];
        for (var i = 0; i < n; i++) { rhsX[i] = pts[i].X; rhsY[i] = pts[i].Y; rhsZ[i] = pts[i].Z; }

        for (var col = 0; col < n; col++)
        {
            var pivot = col;
            var maxAbs = Math.Abs(mat[col, col]);
            for (var r = col + 1; r < n; r++)
            {
                var a = Math.Abs(mat[r, col]);
                if (a > maxAbs) { maxAbs = a; pivot = r; }
            }
            if (maxAbs < 1e-14)
            {
                // Singular fallback: use fit points directly as clamped B-spline controls
                return new NurbsCurve(pts.ToImmutableArray(), Enumerable.Repeat(1.0, n).ToImmutableArray(),
                    knots.ToImmutableArray(), deg, false);
            }
            if (pivot != col)
            {
                for (var c = col; c < n; c++) (mat[col, c], mat[pivot, c]) = (mat[pivot, c], mat[col, c]);
                (rhsX[col], rhsX[pivot]) = (rhsX[pivot], rhsX[col]);
                (rhsY[col], rhsY[pivot]) = (rhsY[pivot], rhsY[col]);
                (rhsZ[col], rhsZ[pivot]) = (rhsZ[pivot], rhsZ[col]);
            }
            var diag = mat[col, col];
            for (var r = col + 1; r < n; r++)
            {
                var f = mat[r, col] / diag;
                if (Math.Abs(f) < 1e-15) continue;
                for (var c = col; c < n; c++) mat[r, c] -= f * mat[col, c];
                rhsX[r] -= f * rhsX[col];
                rhsY[r] -= f * rhsY[col];
                rhsZ[r] -= f * rhsZ[col];
            }
        }
        var cps = new Vec3[n];
        for (var r = n - 1; r >= 0; r--)
        {
            var sx = rhsX[r]; var sy = rhsY[r]; var sz = rhsZ[r];
            for (var c = r + 1; c < n; c++)
            {
                var v = mat[r, c];
                sx -= v * cps[c].X; sy -= v * cps[c].Y; sz -= v * cps[c].Z;
            }
            var d = mat[r, r];
            cps[r] = new Vec3(sx / d, sy / d, sz / d);
        }
        return new NurbsCurve(cps.ToImmutableArray(), Enumerable.Repeat(1.0, n).ToImmutableArray(),
            knots.ToImmutableArray(), deg, false);
    }
}
