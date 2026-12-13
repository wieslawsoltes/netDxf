using System.Collections.Immutable;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;
using netDxf;
using netDxf.Blocks;
using netDxf.Entities;
using netDxf.Shadow;
using netDxf.Shadow.Editor;
using netDxf.Shadow.Geometry;
using netDxf.Shadow.Graph;
using netDxf.Shadow.NetDxf;
using netDxf.Shadow.Rendering;
using netDxf.Shadow.Rendering.SkiaSharp;
using StudioHost = netDxf.Shadow.Studio.Studio;

namespace netDxf.Shadow.Verification;

internal static class Program
{
    private static int Main()
    {
        (string Name, Action Run)[] tests =
        [
            ("capture/public graph and no-op structural sharing", CapturePublicGraph),
            ("capture/detachment and explicit reverse synchronization", CaptureDetachment),
            ("synchronization/canonical edit and node sharing", CanonicalEdit),
            ("synchronization/invalid setter atomicity", InvalidSetter),
            ("synchronization/external touched property conflict", ExternalConflict),
            ("capture/source add and remove", StructuralCapture),
            ("geometry/bulge and affine ellipse", BulgeGeometry),
            ("geometry/rational de Boor quarter circle", NurbsGeometry),
            ("geometry/shared blocks and occurrence transforms", BlockInstances),
            ("spatial/BVH agrees with brute force", SpatialQueries),
            ("graph/crossing split, bridges and shortest path", GraphCrossing),
            ("graph/elevation prevents false connection", GraphElevation),
            ("graph/cycles and parallel edges", GraphCycles),
            ("editor/canonical history and stale-history protection", EditorHistory),
            ("editor/isolated memory branch and snapping", EditorBranch),
            ("render/backend swap, PNG and safe SVG", RenderBackends),
            ("sample/state, render, graph, synchronization and save", IntegratedStudio),
            ("performance/10k lines and snapshot acquisition", PerformanceSmoke),
            ("backport/reader legacy codepage, dimstyle code 5, text width, paper space 67", BackportReaderFixes),
            ("backport/geometry face3d edgeflags, polyfacemesh invisible edges, hatch fallback", BackportGeometryFixes),
            ("render/extended entities, wipeout/mtext masks, locked fade, skia pan cache", ExtendedRenderingAndSkiaOptimizations),
            ("review/xclip hops, image frame, skia order, spatial NaN, mtext mask & codes", ReviewFixesVerification)
        ];
        var failures = 0;
        foreach (var test in tests)
        {
            var timer = Stopwatch.StartNew();
            try { test.Run(); Console.WriteLine($"PASS {test.Name} ({timer.Elapsed.TotalMilliseconds:F1} ms)"); }
            catch (Exception error) { failures++; Console.Error.WriteLine($"FAIL {test.Name}\n{error}"); }
        }
        Console.WriteLine($"Verification: {tests.Length - failures}/{tests.Length} passed.");
        return failures == 0 ? 0 : 1;
    }

    private static void Require(bool condition, string message = "Assertion failed")
    {
        if (!condition) throw new InvalidOperationException(message);
    }
    private static void Near(double actual, double expected, double epsilon = 1e-8)
        => Require(Math.Abs(actual - expected) <= epsilon, $"Expected {expected:R}, got {actual:R}");
    private static void Reject(Action action)
    {
        try { action(); }
        catch (Exception) { return; }
        throw new InvalidOperationException("Expected operation to be rejected.");
    }
    private static ObjectId Id(DxfObject source) => new ObjectId("H:" + source.Handle.ToUpperInvariant());
    private static (DxfDocument Document, ShadowSession Session, Line Line, Circle Circle) Fixture()
    {
        var document = new DxfDocument();
        var line = new Line(new Vector2(0, 0), new Vector2(10, 0));
        var circle = new Circle(new Vector2(20, 0), 5);
        document.Entities.Add(line);
        document.Entities.Add(circle);
        return (document, new ShadowSession(document), line, circle);
    }
    private static CadScene Segments(params (Vec3 A, Vec3 B)[] lines)
    {
        var occurrences = ImmutableArray.CreateBuilder<CadOccurrence>();
        for (var index = 0; index < lines.Length; index++)
        {
            var pair = lines[index];
            occurrences.Add(new CadOccurrence("segment/" + index, new ObjectId("test:" + index), [], CadStyle.Default,
                new CadGeometry([new CadContour([new LineCurve(pair.A, pair.B)])])));
        }
        return new CadScene(Guid.NewGuid(), 0, "Model", occurrences.ToImmutable(), []);
    }

    private static void CapturePublicGraph()
    {
        var fixture = Fixture();
        var snapshot = fixture.Session.Current;
        Require(snapshot.DrawingEntities().Count() == 2, "Expected two model-space entities.");
        Require(snapshot.Read(Id(fixture.Line)).Type == "Line");
        Near(snapshot.Read(Id(fixture.Circle))["Radius"].Number(), 5);
        Require(snapshot.Objects.Count > 2);
        foreach (var node in snapshot.Objects.Values)
            foreach (var reference in node.Properties.Values.SelectMany(value => value.References()))
                Require(snapshot.Objects.ContainsKey(reference), $"Dangling captured reference {reference}.");
        foreach (var issue in snapshot.Diagnostics) Console.WriteLine($"CAPTURE {issue.Code}: {issue.Message}");
        var refreshed = fixture.Session.Refresh();
        if (!ReferenceEquals(snapshot, refreshed))
        {
            var diff = refreshed.Diff(snapshot);
            foreach (var id in diff.Changed.Take(20))
            {
                var before = snapshot.Objects[id];
                var after = refreshed.Objects[id];
                var properties = after.Properties.Where(p => !ShadowValue.Equivalent(before[p.Key], p.Value)).Select(p => p.Key);
                Console.WriteLine($"UNSTABLE {id} {after.Type}: {string.Join(", ", properties)}");
            }
            Console.WriteLine($"REFRESH added={diff.Added.Count}, changed={diff.Changed.Count}, removed={diff.Removed.Count}");
        }
        Require(ReferenceEquals(snapshot, refreshed), "No-op refresh must retain the same snapshot instance.");
    }
    private static void CaptureDetachment()
    {
        var fixture = Fixture();
        var retained = fixture.Session.Current;
        fixture.Line.StartPoint = new Vector3(7, 8, 9);
        Near(retained.Read(Id(fixture.Line))["StartPoint"]["X"].Number(), 0);
        var next = fixture.Session.Refresh();
        Near(next.Read(Id(fixture.Line))["StartPoint"]["X"].Number(), 7);
        Near(retained.Read(Id(fixture.Line))["StartPoint"]["X"].Number(), 0);
        Require(next.Revision > retained.Revision);
    }
    private static void CanonicalEdit()
    {
        var fixture = Fixture();
        var before = fixture.Session.Current;
        var change = new ShadowPropertyEdit(Id(fixture.Line), "StartPoint", before.Read(Id(fixture.Line))["StartPoint"].Value, ShadowValue.From(new Vec3(2, 3, 4)));
        var after = fixture.Session.Apply(ShadowEditBatch.Create(before, change));
        Near(fixture.Line.StartPoint.X, 2);
        Near(after.Read(Id(fixture.Line))["StartPoint"]["Z"].Number(), 4);
        Require(ReferenceEquals(before.Objects[Id(fixture.Circle)], after.Objects[Id(fixture.Circle)]));
        Require(after.Diff(before).Changed.Contains(Id(fixture.Line)));
        Reject(() => fixture.Session.Apply(ShadowEditBatch.Create(before, change)));
    }
    private static void InvalidSetter()
    {
        var fixture = Fixture();
        var before = fixture.Session.Current;
        var batch = ShadowEditBatch.Create(before,
            new ShadowPropertyEdit(Id(fixture.Line), "StartPoint", before.Read(Id(fixture.Line))["StartPoint"].Value, ShadowValue.From(new Vec3(9, 9))),
            new ShadowPropertyEdit(Id(fixture.Circle), "Radius", before.Read(Id(fixture.Circle))["Radius"].Value, ShadowValue.From(-2.0)));
        Reject(() => fixture.Session.Apply(batch));
        Near(fixture.Line.StartPoint.X, 0);
        Near(fixture.Circle.Radius, 5);
        Require(ReferenceEquals(before, fixture.Session.Current));
    }
    private static void ExternalConflict()
    {
        var fixture = Fixture();
        var before = fixture.Session.Current;
        fixture.Line.StartPoint = new Vector3(1, 0, 0);
        var change = new ShadowPropertyEdit(Id(fixture.Line), "StartPoint", before.Read(Id(fixture.Line))["StartPoint"].Value, ShadowValue.From(new Vec3(2, 0)));
        Reject(() => fixture.Session.Apply(ShadowEditBatch.Create(before, change)));
        Near(fixture.Line.StartPoint.X, 1);
        fixture.Session.Refresh();
    }
    private static void StructuralCapture()
    {
        var fixture = Fixture();
        var before = fixture.Session.Current;
        var added = new Line(new Vector2(3, 4), new Vector2(5, 6));
        fixture.Session.MutateSource(document => document.Entities.Add(added));
        Require(fixture.Session.Current.DrawingEntities().Count() == 3);
        var id = Id(added);
        Require(fixture.Session.Current.EntityIds.Contains(id));
        fixture.Session.MutateSource(document => document.Entities.Remove(added));
        Require(fixture.Session.Current.DrawingEntities().Count() == 2);
        Require(!fixture.Session.Current.Objects.ContainsKey(id));
        Require(before.DrawingEntities().Count() == 2);
    }
    private static void BulgeGeometry()
    {
        var curve = StandardEntityProjector.Bulge(new Vec3(0, 0), new Vec3(10, 0), 1);
        Near(Vec3.Distance(curve.Start, new Vec3(0, 0)), 0);
        Near(Vec3.Distance(curve.End, new Vec3(10, 0)), 0);
        Near(Math.Abs(curve.At(0.5).Y), 5);
        var matrix = Affine3.Move(new Vec3(100, -20)) * Affine3.RotateZ(0.3) * Affine3.Scale(new Vec3(2, -3, 1));
        var transformed = curve.Transform(matrix);
        for (var index = 0; index <= 10; index++)
            Near(Vec3.Distance(transformed.At(index / 10.0), matrix.Point(curve.At(index / 10.0))), 0, 1e-6);
    }
    private static void NurbsGeometry()
    {
        var curve = new NurbsCurve([new Vec3(1, 0), new Vec3(1, 1), new Vec3(0, 1)], [1, Math.Sqrt(0.5), 1], [0, 0, 0, 1, 1, 1], 2);
        Near(curve.At(0.5).X, Math.Sqrt(0.5));
        Near(curve.At(0.5).Y, Math.Sqrt(0.5));
        Near(Vec3.Distance(curve.End, new Vec3(0, 1)), 0);
        Require(CurveSampler.Sample(curve, new SamplingOptions(0.001)).Length > 10);
        Reject(() => new NurbsCurve([Vec3.Zero, Vec3.UnitX], [1, -1], [0, 0, 1, 1], 1));
    }
    private static void BlockInstances()
    {
        var document = new DxfDocument();
        var block = new Block("shared");
        block.Entities.Add(new Line(new Vector2(0, 0), new Vector2(10, 0)));
        var first = new Insert(block, new Vector2(20, 30));
        var second = new Insert(block, new Vector2(-20, -30)) { Rotation = 90 };
        document.Entities.Add(first);
        document.Entities.Add(second);
        var session = new ShadowSession(document);
        var occurrences = new CadSceneBuilder().Build(session.Current).Occurrences;
        Require(occurrences.Length == 2);
        Require(occurrences[0].Entity == occurrences[1].Entity);
        Require(occurrences[0].Key != occurrences[1].Key);
        var firstCurve = occurrences.Single(item => item.InsertPath.Contains(Id(first))).Geometry.Contours[0].Curves[0];
        Near(firstCurve.Start.X, 20);
        Near(firstCurve.End.X, 30);
        var secondCurve = occurrences.Single(item => item.InsertPath.Contains(Id(second))).Geometry.Contours[0].Curves[0];
        Near(secondCurve.End.X, -20);
        Near(secondCurve.End.Y, -20);
    }
    private static void SpatialQueries()
    {
        var random = new Random(1776);
        var boxes = Enumerable.Range(0, 500).Select(_ =>
        {
            var x = random.NextDouble() * 100;
            var y = random.NextDouble() * 100;
            return new Bounds2(x, y, x + random.NextDouble() * 5, y + random.NextDouble() * 5);
        }).ToArray();
        var index = new SpatialIndex(boxes);
        for (var iteration = 0; iteration < 100; iteration++)
        {
            var x = random.NextDouble() * 100;
            var y = random.NextDouble() * 100;
            var query = new Bounds2(x, y, x + 8, y + 8);
            Require(index.Query(query).Order().SequenceEqual(Enumerable.Range(0, boxes.Length).Where(n => boxes[n].Intersects(query))));
        }
    }
    private static void GraphCrossing()
    {
        var graph = new TopologyBuilder().Build(Segments((new Vec3(-10, 0), new Vec3(10, 0)), (new Vec3(0, -10), new Vec3(0, 10))));
        Require(graph.Nodes.Length == 5, "A crossing must create one junction.");
        Require(graph.Edges.Length == 4);
        Require(graph.Junctions.Single().Edges.Length == 4);
        Require(graph.Bridges().Length == 4);
        Require(graph.CycleRank == 0);
        var left = graph.Nodes.Single(n => n.Position.X == -10).Id;
        var top = graph.Nodes.Single(n => n.Position.Y == 10).Id;
        Near(graph.ShortestPath(left, top)!.Length, 20);
    }
    private static void GraphElevation()
    {
        var graph = new TopologyBuilder().Build(Segments((new Vec3(-10, 0), new Vec3(10, 0)), (new Vec3(0, -10, 2), new Vec3(0, 10, 2))));
        Require(graph.ConnectedComponents().Length == 2);
        Require(graph.Edges.Length == 2);
    }
    private static void GraphCycles()
    {
        var graph = new TopologyBuilder().Build(Segments((Vec3.Zero, new Vec3(10, 0)), (new Vec3(10, 0), new Vec3(10, 10)), (new Vec3(10, 10), new Vec3(0, 10)), (new Vec3(0, 10), Vec3.Zero)));
        Require(graph.CycleRank == 1);
        Require(graph.Bridges().IsEmpty);
        var parallel = new TopologyBuilder().Build(Segments((Vec3.Zero, new Vec3(10, 0)), (Vec3.Zero, new Vec3(10, 0))));
        Require(parallel.CycleRank == 1);
        Require(parallel.Bridges().IsEmpty);
    }
    private static void EditorHistory()
    {
        var fixture = Fixture();
        var editor = new EditorSession(fixture.Session);
        var original = fixture.Session.Current;
        editor.SetProperty(Id(fixture.Line), "StartPoint", ShadowValue.From(new Vec3(3, 4)));
        Near(fixture.Line.StartPoint.X, 3);
        editor.Undo();
        Near(fixture.Line.StartPoint.X, 0);
        editor.Redo();
        Near(fixture.Line.StartPoint.X, 3);
        Near(original.Read(Id(fixture.Line))["StartPoint"]["X"].Number(), 0);
        fixture.Session.MutateSource(_ => fixture.Line.StartPoint = new Vector3(8, 0, 0));
        Reject(() => editor.Undo());
        editor.ResetHistory();
        editor.SetProperty(Id(fixture.Line), "StartPoint", ShadowValue.From(new Vec3(9, 0)));
        Near(fixture.Line.StartPoint.X, 9);
    }
    private static void EditorBranch()
    {
        var fixture = Fixture();
        var memory = new ShadowMemoryStore(fixture.Session.Current);
        var editor = new EditorSession(memory);
        editor.SetProperty(Id(fixture.Line), "StartPoint", ShadowValue.From(new Vec3(5, 0)));
        Near(fixture.Line.StartPoint.X, 0);
        var rendering = new RenderCompiler().Compile(fixture.Session.Current);
        Require(RenderCompiler.HitTest(rendering, new Vec3(5, 0), 0.1)?.Entity == Id(fixture.Line));
        var snap = Snapping.Find(rendering, new Vec3(0.04, 0.03), 0.1, SnapMode.Vertex);
        Require(snap is not null);
        Near(snap!.Position.X, 0);
    }
    private static void RenderBackends()
    {
        var fixture = Fixture();
        fixture.Session.MutateSource(document => document.Entities.Add(new Text("<script>& Unicode Ω", new Vector2(0, 10), 3)));
        var compiler = new RenderCompiler();
        var rendering = compiler.Compile(fixture.Session.Current);
        Require(ReferenceEquals(rendering, compiler.Compile(fixture.Session.Current)));
        using var host = new RenderHost(new Dictionary<string, Func<IRenderBackend>>
        {
            ["skia"] = () => new SkiaRenderBackend(),
            ["svg"] = () => new SvgRenderBackend()
        }, "skia");
        var frame = new RenderFrame(rendering, Viewport.Fit(rendering.Bounds, 640, 360));
        var png = host.Render(frame);
        Require(png.ContentType == "image/png");
        Require(png.Bytes.Take(8).SequenceEqual(new byte[] { 137, 80, 78, 71, 13, 10, 26, 10 }));
        host.Swap("svg");
        var svg = host.Render(frame);
        var xml = XDocument.Parse(Encoding.UTF8.GetString(svg.Bytes));
        Require(!xml.Descendants().Any(element => element.Name.LocalName == "script"));
        Require(xml.Descendants().Any(element => element.Name.LocalName == "text"));
        Directory.CreateDirectory("artifacts");
        File.WriteAllBytes("artifacts/sample.png", png.Bytes);
        File.WriteAllBytes("artifacts/sample.svg", svg.Bytes);
    }
    private static void IntegratedStudio()
    {
        using var studio = new StudioHost();
        var options = new JsonSerializerOptions(JsonSerializerDefaults.Web);
        var state = JsonSerializer.SerializeToElement(studio.State(), options);
        var revision = state.GetProperty("revision").GetInt64();
        Require(state.GetProperty("occurrences").GetInt32() > 10);
        _ = JsonSerializer.Serialize(studio.Graph(CancellationToken.None));
        var image = studio.Render(800, 500, null, null, null, "skia", null, CancellationToken.None);
        Require(image.Bytes.Length > 1000);
        studio.Retain(revision);
        studio.SourceDemo(revision);
        var after = JsonSerializer.SerializeToElement(studio.State(), options);
        Require(after.GetProperty("revision").GetInt64() > revision);
        var saved = studio.Save();
        Require(saved.Length > 1000);
        studio.Load(new MemoryStream(saved));
        _ = JsonSerializer.Serialize(studio.State());
    }
    private static void PerformanceSmoke()
    {
        var document = new DxfDocument();
        for (var index = 0; index < 10000; index++)
            document.Entities.Add(new Line(new Vector2(index % 100, index / 100), new Vector2(index % 100 + 0.75, index / 100 + 0.75)));
        var timer = Stopwatch.StartNew();
        var allocated = GC.GetAllocatedBytesForCurrentThread();
        var session = new ShadowSession(document);
        var captureMs = timer.Elapsed.TotalMilliseconds;
        var bytes = GC.GetAllocatedBytesForCurrentThread() - allocated;
        var snapshot = session.Current;
        timer.Restart();
        for (var index = 0; index < 1000000; index++) Require(ReferenceEquals(snapshot, session.Current));
        var readsMs = timer.Elapsed.TotalMilliseconds;
        timer.Restart();
        Require(ReferenceEquals(snapshot, session.Refresh()));
        var refreshMs = timer.Elapsed.TotalMilliseconds;
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            entities = 10000, objects = snapshot.Objects.Count, captureMs, allocatedBytes = bytes,
            millionSnapshotReadsMs = readsMs, noOpRefreshMs = refreshMs
        }));
    }

    private static void BackportReaderFixes()
    {
        // Build a valid AutoCad2000 DXF, then inject the 4 legacy patterns our backports fix:
        // 1. Non-underscore DOS850 $DWGCODEPAGE
        // 2. Legacy DIMSTYLE code 5 string arrow block name ("_DOT")
        // 3. Out-of-range TEXT width factor (group code 41 = 0.0 -> must clamp to 1.0, not TextSize)
        // 4. Paper-space LINE (67=1) with no 330 owner handle -> must route to *Paper_Space
        var seed = new DxfDocument(netDxf.Header.DxfVersion.AutoCad2000);
        seed.DrawingVariables.TextSize = 9.0;
        seed.Entities.Add(new Text("WidthFallback", Vector2.Zero, 5.0));
        using var seedStream = new MemoryStream();
        seed.Save(seedStream);
        var dxfText = Encoding.ASCII.GetString(seedStream.ToArray()).Replace("\r\n", "\n");
        // 1. Replace ANSI_1252 with DOS850
        dxfText = dxfText.Replace("ANSI_1252", "DOS850");
        // 2. Inject legacy DIMBLK code 5 string "_DOT" into Standard DIMSTYLE
        dxfText = dxfText.Replace("AcDbDimStyleTableRecord\n2\nStandard\n", "AcDbDimStyleTableRecord\n2\nStandard\n5\n_DOT\n");
        // 3. Set Text width factor (41) to invalid 0.0
        dxfText = dxfText.Replace("WidthFallback\n", "WidthFallback\n41\n0.0\n");
        // 4. Add a paper-space LINE with 67=1 and no 330 owner before ENDSEC of ENTITIES
        var entitiesIdx = dxfText.IndexOf("ENTITIES\n", StringComparison.Ordinal);
        var entitiesEnd = dxfText.IndexOf("0\nENDSEC\n", entitiesIdx, StringComparison.Ordinal);
        Require(entitiesIdx > 0 && entitiesEnd > entitiesIdx, "Seed DXF must contain ENTITIES section.");
        const string paperLine =
            "0\nLINE\n5\nFFF1\n100\nAcDbEntity\n67\n1\n8\n0\n100\nAcDbLine\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n0.0\n31\n0.0\n";
        dxfText = dxfText.Insert(entitiesEnd, paperLine);

        using var stream = new MemoryStream(Encoding.ASCII.GetBytes(dxfText));
        var doc = DxfDocument.Load(stream);
        Require(doc is not null, "DXF with DOS850, legacy DIMSTYLE code 5, bad text width, and code 67 must load.");
        Require(doc!.Entities.Texts.Count() == 1, "Expected 1 model-space text.");
        Near(doc.Entities.Texts.First().WidthFactor, 1.0, 1e-6);
        Require(!doc.Entities.Lines.Any(), "Group 67=1 line without 330 owner must route out of Model space.");
        var paperSpace = doc.Blocks["*Paper_Space"];
        Require(paperSpace is not null && paperSpace.Entities.OfType<Line>().Any(),
            "Group 67=1 line without 330 owner must route to *Paper_Space.");
    }

    private static void BackportGeometryFixes()
    {
        // 1. Face3D EdgeFlags hides invisible edges and stays wireframe (Filled = false)
        var doc = new DxfDocument();
        var face = new Face3D(
            new Vector3(0, 0, 0),
            new Vector3(10, 0, 0),
            new Vector3(10, 10, 0),
            new Vector3(0, 10, 0))
        {
            EdgeFlags = Face3DEdgeFlags.Second | Face3DEdgeFlags.Fourth
        };
        doc.Entities.Add(face);

        // 2. PolyfaceMesh negative vertex index hides that edge
        var mesh = new PolyfaceMesh(
            [new Vector3(20, 0, 0), new Vector3(30, 0, 0), new Vector3(30, 10, 0), new Vector3(20, 10, 0)],
            [new PolyfaceMeshFace([1, -2, 3, -4])]);
        doc.Entities.Add(mesh);

        // 3. Degenerate zero-spacing hatch pattern must fall back to boundary contours rather than dropping entity
        var pattern = new HatchPattern("DEGEN");
        pattern.LineDefinitions.Add(new HatchPatternLineDefinition
        {
            Angle = 0,
            Origin = Vector2.Zero,
            Delta = Vector2.Zero
        });
        var hatch = new Hatch(pattern, [new HatchBoundaryPath([new Line(new Vector2(40, 0), new Vector2(50, 0)), new Line(new Vector2(50, 0), new Vector2(50, 10)), new Line(new Vector2(50, 10), new Vector2(40, 10)), new Line(new Vector2(40, 10), new Vector2(40, 0))])], false);
        doc.Entities.Add(hatch);

        var session = new ShadowSession(doc);
        var builder = new CadSceneBuilder();
        var scene = builder.Build(session.Current, new SceneOptions { Layout = "Model" });

        var faceOcc = scene.Occurrences.First(o => o.Entity == Id(face));
        Require(!faceOcc.Geometry.Filled, "Face3D must not be filled.");
        Require(faceOcc.Geometry.Contours.Length == 2, $"Face3D with 2 hidden edges should emit 2 visible contours, got {faceOcc.Geometry.Contours.Length}.");

        var meshOcc = scene.Occurrences.First(o => o.Entity == Id(mesh));
        Require(meshOcc.Geometry.Contours.Length == 2, $"PolyfaceMesh face [1,-2,3,-4] should emit 2 visible edges, got {meshOcc.Geometry.Contours.Length}.");

        var hatchOcc = scene.Occurrences.First(o => o.Entity == Id(hatch));
        Require(hatchOcc.Geometry.Contours.Length >= 1, "Degenerate hatch pattern should fall back to boundary contours instead of empty geometry.");
    }

    private static void ExtendedRenderingAndSkiaOptimizations()
    {
        var doc = new DxfDocument();
        doc.DrawingVariables.PdMode = netDxf.Header.PointShape.CircleCross;
        doc.DrawingVariables.PdSize = 4.0;

        var pt = new Point(new Vector3(5, 5, 0));
        var ray = new Ray(new Vector3(0, 0, 0), new Vector3(1, 0, 0));
        var xline = new XLine(new Vector3(0, 10, 0), new Vector3(0, 1, 0));
        var wipeout = new Wipeout(new ClippingBoundary(0, 0, 10, 10));
        var leader = new Leader([new Vector2(20, 0), new Vector2(30, 10), new Vector2(40, 10)])
        {
            ShowArrowhead = true,
            HasHookline = true
        };
        var mline = new MLine([new Vector2(0, 20), new Vector2(20, 20), new Vector2(20, 35)]);
        var pmesh = new PolygonMesh(2, 2, [new Vector3(30, 20, 0), new Vector3(40, 20, 0), new Vector3(30, 30, 0), new Vector3(40, 30, 0)]);
        var tol = new Tolerance(new ToleranceEntry { GeometricSymbol = ToleranceGeometricSymbol.Position, Tolerance1 = new ToleranceValue(true, "0.05", ToleranceMaterialCondition.None) })
        {
            Position = new Vector3(50, 10, 0)
        };
        var mtext = new MText("MASKED", new Vector3(50, 25, 0), 3.0)
        {
            BackgroundFill = new MTextBackgroundFill { Flags = MTextBackgroundFillFlags.UseColor | MTextBackgroundFillFlags.UseDrawingWindowColor, ScaleFactor = 1.5 }
        };
        var lockedLayer = doc.Layers.Add(new netDxf.Tables.Layer("LOCKED_FADE") { IsLocked = true });
        var lockedLine = new Line(new Vector2(0, -10), new Vector2(20, -10)) { Layer = lockedLayer };

        doc.Entities.Add(pt);
        doc.Entities.Add(ray);
        doc.Entities.Add(xline);
        doc.Entities.Add(wipeout);
        doc.Entities.Add(leader);
        doc.Entities.Add(mline);
        doc.Entities.Add(pmesh);
        doc.Entities.Add(tol);
        doc.Entities.Add(mtext);
        doc.Entities.Add(lockedLine);

        var session = new ShadowSession(doc);
        var compiler = new RenderCompiler();
        var renderScene = compiler.Compile(session.Current);

        // Verify new entity projections emitted geometry
        Require(renderScene.Items.Any(i => i.Entity == Id(pt) && i.Contours.Length >= 3), "Point with PDMODE=CircleCross should emit cross + circle contours.");
        Require(renderScene.Items.Any(i => i.Entity == Id(ray) && !i.Contours.IsDefaultOrEmpty), "Ray should emit contour.");
        Require(renderScene.Items.Any(i => i.Entity == Id(xline) && !i.Contours.IsDefaultOrEmpty), "XLine should emit contour.");
        Require(renderScene.Items.Any(i => i.Entity == Id(wipeout) && !i.Regions.IsDefaultOrEmpty && i.Regions[0].Argb == CadRegion.BackgroundMaskArgb), "Wipeout should emit background-masked fill region.");
        Require(renderScene.Items.Any(i => i.Entity == Id(leader) && !i.Regions.IsDefaultOrEmpty), "Leader with ShowArrowhead should emit filled arrowhead region.");
        Require(renderScene.Items.Any(i => i.Entity == Id(mline) && i.Contours.Length >= 2), "MLine should emit parallel offset contours.");
        Require(renderScene.Items.Any(i => i.Entity == Id(pmesh) && i.Contours.Length >= 4), "PolygonMesh 2x2 should emit U and V grid contours.");
        Require(renderScene.Items.Any(i => i.Entity == Id(tol)), "Tolerance should emit frame and text components.");
        Require(renderScene.Items.Any(i => i.Entity == Id(mtext) && !i.Regions.IsDefaultOrEmpty), "MText with BackgroundFill should emit mask region.");

        var lockedItem = renderScene.Items.First(i => i.Entity == Id(lockedLine));
        Require((lockedItem.Style.Argb >> 24) < 200, "Entity on locked layer should be alpha-faded.");

        // Verify zero-alloc SpatialIndex.Query(rect, List<int>) matches Query(rect)
        var listResults = new List<int>();
        renderScene.Index.Query(renderScene.Bounds, listResults);
        listResults.Sort();
        var immResults = renderScene.Index.Query(renderScene.Bounds).Order().ToList();
        Require(listResults.SequenceEqual(immResults), "Zero-alloc SpatialIndex.Query(rect, List<int>) must match Query(rect).");

        // Verify SVG resolves BackgroundMaskArgb to actual frame background & SkiaSharp pan-invariant picture works
        var vp = Viewport.Fit(renderScene.Bounds, 320, 240);
        var frame1 = new RenderFrame(renderScene, vp, Background: 0xff112233u);
        var svgBytes = new SvgRenderBackend().Render(frame1).Bytes;
        var svg = Encoding.UTF8.GetString(svgBytes);
        Require(svg.Contains("#112233", StringComparison.OrdinalIgnoreCase), "SVG should resolve Wipeout/MText BackgroundMaskArgb to frame background.");

        using var skia = new SkiaRenderBackend();
        var px1 = skia.RenderPixels(frame1).Bytes;
        var vpPanned = vp with { Center = vp.Center + new Vec3(5, -3) };
        var px2 = skia.RenderPixels(frame1 with { Viewport = vpPanned }).Bytes;
        Require(px1.Length == 320 * 240 * 4 && px2.Length == 320 * 240 * 4, "SkiaSharp pooled surface & pan-invariant SKPicture must produce full RGBA buffers.");
        Require(!px1.AsSpan().SequenceEqual(px2), "Panned Skia render should visibly translate rendered scene.");
    }

    private static void ReviewFixesVerification()
    {
        // 1. SpatialIndex skips non-finite bounds cleanly without poisoning queries
        var nanIndex = new SpatialIndex([
            new Bounds2(double.NaN, 0, 10, 10),
            new Bounds2(double.NegativeInfinity, 0, 10, 10),
            new Bounds2(0, 0, 10, 10)
        ]);
        var hits = nanIndex.Query(new Bounds2(2, 2, 5, 5));
        Require(hits.Length == 1 && hits[0] == 2, "SpatialIndex must skip non-finite bounds and still return valid hits.");

        // 2. ProjectImage honors RasterVariables.DisplayFrame == false
        var imgDoc = new DxfDocument();
        imgDoc.RasterVariables.DisplayFrame = false;
        var imgDef = new netDxf.Objects.ImageDefinition("demo.png", 100, 96, 100, 96, netDxf.Units.ImageResolutionUnits.Inches);
        var img = new netDxf.Entities.Image(imgDef, new Vector3(0, 0, 0), 20, 10);
        imgDoc.Entities.Add(img);
        var imgSession = new ShadowSession(imgDoc);
        var imgScene = new CadSceneBuilder().Build(imgSession.Current);
        var imgOcc = imgScene.Occurrences.First(o => o.Entity == Id(img));
        Require(imgOcc.Geometry.Contours.IsEmpty, "Image with RasterVariables.DisplayFrame = false must suppress frame contours.");

        // 3. SnapshotAuxIndex walks 3+ owner hops for DxfSpatialFilter (SPATIAL_FILTER -> ACAD_FILTER -> ACAD_XDICTIONARY -> Insert)
        var blkDoc = new DxfDocument();
        var blk = new Block("XCLIP_BLK");
        blk.Entities.Add(new Line(new Vector2(0, 0), new Vector2(100, 0)));
        blkDoc.Blocks.Add(blk);
        var ins = new Insert(blk, new Vector3(0, 0, 0));
        blkDoc.Entities.Add(ins);
        var baseSnap = new ShadowSession(blkDoc).Current;
        var insId = Id(ins);
        var xdictId = new ObjectId("H:XDICT_TEST");
        var filterDictId = new ObjectId("H:FDICT_TEST");
        var sfId = new ObjectId("H:SF_TEST");
        var xdictObj = new ShadowObject(xdictId, "netDxf.Objects.DxfDictionary", ShadowObjectKind.Object,
            ImmutableDictionary<string, ShadowValue>.Empty.Add("Owner", new ShadowValue.Reference(insId)), ImmutableHashSet<string>.Empty);
        var filterDictObj = new ShadowObject(filterDictId, "netDxf.Objects.DxfDictionary", ShadowObjectKind.Object,
            ImmutableDictionary<string, ShadowValue>.Empty.Add("Owner", new ShadowValue.Reference(xdictId)), ImmutableHashSet<string>.Empty);
        var sfObj = new ShadowObject(sfId, "netDxf.Objects.DxfSpatialFilter", ShadowObjectKind.Object,
            ImmutableDictionary<string, ShadowValue>.Empty
                .Add("Owner", new ShadowValue.Reference(filterDictId))
                .Add("IsClippingEnabled", ShadowValue.From(true))
                .Add("Boundary", new ShadowValue.Sequence([ShadowValue.From(new Vec3(0, -10, 0), true), ShadowValue.From(new Vec3(50, 10, 0), true)])),
            ImmutableHashSet<string>.Empty);
        var snapWith3Hop = baseSnap with
        {
            Objects = baseSnap.Objects.SetItem(xdictId, xdictObj).SetItem(filterDictId, filterDictObj).SetItem(sfId, sfObj)
        };
        var clippedScene = new CadSceneBuilder().Build(snapWith3Hop);
        var clippedOcc = clippedScene.Occurrences.First(o => o.InsertPath.Contains(insId));
        Require(!clippedOcc.ClipPolygons.IsDefaultOrEmpty, "3-hop DxfSpatialFilter owner chain must attach clip polygon to Insert occurrences.");

        // 4. SkiaRenderBackend RetainedWorldScene preserves CAD painter's order across >= 32 items
        var painterItems = ImmutableArray.CreateBuilder<RenderItem>();
        var bounds = new Bounds2(0, 0, 100, 100);
        // 30 filler lines, then red horizontal (z0), green vertical crossing center (z1), red horizontal crossing center (z2)
        for (var i = 0; i < 30; i++)
        {
            var c = new RenderContour([new Vec3(1, i + 1, 0), new Vec3(5, i + 1, 0)], false);
            painterItems.Add(new RenderItem($"fill-{i}", new ObjectId($"E:f{i}"), [], CadStyle.Default with { Argb = 0xff404040u, Lineweight = 0.25 },
                [c], false, null, null, new Bounds2(1, i + 1, 5, i + 1)));
        }
        var redStyle = CadStyle.Default with { Argb = 0xffff0000u, Lineweight = 2.0 };
        var greenStyle = CadStyle.Default with { Argb = 0xff00ff00u, Lineweight = 2.0 };
        painterItems.Add(new RenderItem("red-bottom", new ObjectId("E:r0"), [], redStyle,
            [new RenderContour([new Vec3(10, 50, 0), new Vec3(90, 50, 0)], false)], false, null, null, new Bounds2(10, 50, 90, 50)));
        painterItems.Add(new RenderItem("green-middle", new ObjectId("E:g1"), [], greenStyle,
            [new RenderContour([new Vec3(50, 10, 0), new Vec3(50, 90, 0)], false)], false, null, null, new Bounds2(50, 10, 50, 90)));
        painterItems.Add(new RenderItem("red-top", new ObjectId("E:r2"), [], redStyle,
            [new RenderContour([new Vec3(10, 50, 0), new Vec3(90, 50, 0)], false)], false, null, null, new Bounds2(10, 50, 90, 50)));
        var painterList = painterItems.ToImmutable();
        var painterScene = new RenderScene(Guid.NewGuid(), 1, "Model", painterList, bounds,
            new SpatialIndex(painterList.Select(it => it.Bounds)), []);
        var pVp = Viewport.Fit(bounds, 100, 100);
        using var skia = new SkiaRenderBackend();
        var rgba = skia.RenderPixels(new RenderFrame(painterScene, pVp, Background: 0xff000000u)).Bytes;
        var centerOff = (50 * 100 + 50) * 4;
        Require(rgba[centerOff] > 200 && rgba[centerOff + 1] < 40,
            $"RetainedWorldScene must preserve painter's order (expected red on top at center, got R={rgba[centerOff]}, G={rgba[centerOff + 1]}).");

        // 5. RenderGeometryCompiler preserves authored MText ScaleFactor margin & does not clobber non-mask regions
        var mtDoc = new DxfDocument();
        var mtSmall = new MText(@"\pxqc;TEXT", new Vector3(0, 0, 0), 4.0)
        {
            BackgroundFill = new MTextBackgroundFill { Flags = MTextBackgroundFillFlags.UseColor | MTextBackgroundFillFlags.UseDrawingWindowColor, ScaleFactor = 1.5 }
        };
        var mtWide = new MText(@"\pxqc;TEXT", new Vector3(0, 30, 0), 4.0)
        {
            BackgroundFill = new MTextBackgroundFill { Flags = MTextBackgroundFillFlags.UseColor | MTextBackgroundFillFlags.UseDrawingWindowColor, ScaleFactor = 3.0 }
        };
        mtDoc.Entities.Add(mtSmall);
        mtDoc.Entities.Add(mtWide);
        var mtSnap = new ShadowSession(mtDoc).Current;
        var mtRender = new RenderCompiler().Compile(mtSnap);
        var itemSmall = mtRender.Items.First(i => i.Entity == Id(mtSmall));
        var itemWide = mtRender.Items.First(i => i.Entity == Id(mtWide));
        var smallW = itemSmall.Regions[0].Contours[0].Points.Max(p => p.X) - itemSmall.Regions[0].Contours[0].Points.Min(p => p.X);
        var wideW = itemWide.Regions[0].Contours[0].Points.Max(p => p.X) - itemWide.Regions[0].Contours[0].Points.Min(p => p.X);
        Require(wideW > smallW + 4.0, $"Authored MText ScaleFactor=3.0 must produce a wider mask than 1.5 (small={smallW:F2}, wide={wideW:F2}).");

        // 6. SpatialIndex.Refit rebuilds BVH when non-finite NaN bounds refit to valid finite bounds
        var refitSource = new SpatialIndex([
            new Bounds2(double.NaN, 0, 10, 10),
            new Bounds2(0, 0, 10, 10)
        ]);
        Require(refitSource.Query(new Bounds2(20, 20, 30, 30)).IsEmpty, "Initial NaN entry must not appear in SpatialIndex.");
        var refitted = refitSource.Refit([new KeyValuePair<int, Bounds2>(0, new Bounds2(20, 20, 30, 30))]);
        var refitHits = refitted.Query(new Bounds2(22, 22, 25, 25));
        Require(refitHits.Length == 1 && refitHits[0] == 0,
            "SpatialIndex.Refit from NaN bounds to finite bounds must rebuild BVH and return the refitted item.");
        var keptHits = refitted.Query(new Bounds2(2, 2, 5, 5));
        Require(keptHits.Length == 1 && keptHits[0] == 1,
            "SpatialIndex.Refit must retain existing finite items after BVH rebuild.");

        // 7. Table with HorizontalDirection || Normal falls back to orthonormal (basis.X, basis.Y) in both projection and block-cell expansion
        var tblDoc = new DxfDocument();
        var cellBlk = new Block("TBL_CELL_BLK");
        cellBlk.Entities.Add(new Line(new Vector2(0, 0), new Vector2(10, 0)));
        tblDoc.Blocks.Add(cellBlk);
        var tblBaseSnap = new ShadowSession(tblDoc).Current;
        var cellBlkId = tblBaseSnap.Objects.Values
            .First(o => o.Kind == ShadowObjectKind.Block && string.Equals(tblBaseSnap.Read(o.Id)["Name"].Text, "TBL_CELL_BLK", StringComparison.OrdinalIgnoreCase)).Id;
        var tblId = new ObjectId("H:TBL_SINGULAR");
        var cellStruct = new ShadowValue.Structure("TableCell", ImmutableDictionary<string, ShadowValue>.Empty
            .Add("Row", ShadowValue.From(0.0))
            .Add("Column", ShadowValue.From(0.0))
            .Add("CellType", ShadowValue.From(2.0))
            .Add("Block", new ShadowValue.Reference(cellBlkId))
            .Add("AutoFit", ShadowValue.From(false))
            .Add("BlockScale", ShadowValue.From(1.0)));
        var tblObj = new ShadowObject(tblId, "netDxf.Entities.Table", ShadowObjectKind.Entity,
            ImmutableDictionary<string, ShadowValue>.Empty
                .Add("Normal", ShadowValue.From(Vec3.UnitZ, false))
                .Add("HorizontalDirection", ShadowValue.From(Vec3.UnitZ, false))
                .Add("Position", ShadowValue.From(Vec3.Zero, false))
                .Add("RowHeights", new ShadowValue.Sequence([ShadowValue.From(10.0)]))
                .Add("ColumnWidths", new ShadowValue.Sequence([ShadowValue.From(20.0)]))
                .Add("Cells", new ShadowValue.Sequence([cellStruct]))
                .Add("IsVisible", ShadowValue.From(true)),
            ImmutableHashSet<string>.Empty);
        var modelBlockId = tblBaseSnap.Layout("Model")["AssociatedBlock"].Id
            ?? throw new InvalidOperationException("Model layout has no AssociatedBlock.");
        var modelBlockObj = tblBaseSnap.Objects[modelBlockId];
        var existingEntities = modelBlockObj["Entities"] is ShadowValue.Sequence seq ? seq.Items : ImmutableArray<ShadowValue>.Empty;
        var updatedModelBlock = modelBlockObj with
        {
            Properties = modelBlockObj.Properties.SetItem("Entities", new ShadowValue.Sequence(existingEntities.Add(new ShadowValue.Reference(tblId))))
        };
        var tblSnap = tblBaseSnap with
        {
            Objects = tblBaseSnap.Objects.SetItem(tblId, tblObj).SetItem(modelBlockId, updatedModelBlock)
        };
        var tblRender = new RenderCompiler().Compile(tblSnap);
        var tblItem = tblRender.Items.First(i => i.Entity == tblId);
        Require(tblItem.Bounds.Width > 19.0 && tblItem.Bounds.Height > 9.0,
            $"Table with HorizontalDirection || Normal must use orthonormal fallback basis (got {tblItem.Bounds.Width:F2}x{tblItem.Bounds.Height:F2}).");
        var cellItem = tblRender.Items.First(i => i.InsertPath.Contains(tblId));
        Require(cellItem.Bounds.Width > 9.0,
            $"Expanded Table block cell with HorizontalDirection || Normal must preserve horizontal span (got {cellItem.Bounds.Width:F2}).");
    }
}
