// Copyright (c) netDxf contributors. Licensed under the MIT License.
using System.Text;
using netDxf;
using netDxf.Blocks;
using netDxf.Entities;
using netDxf.Header;
using netDxf.IO;
using netDxf.Objects;
using netDxf.Tables;

namespace NetDxf.Conformance;

internal static partial class Program
{
    private static void RegisterFormatAuditFixesTests()
    {
        Run("audit-fixes/binary-r12-header-probe", AuditBinaryR12HeaderProbe);
        Run("audit-fixes/mif-cjk-escapes", AuditMifCjkEscapes);
        Run("audit-fixes/dwgcodepage-names", AuditDwgCodePageNames);
        Run("audit-fixes/viewport-corners-elevation-frozen", AuditViewportFixes);
        Run("audit-fixes/spline-2d-normal-partial-weights", AuditSplineFixes);
        Run("audit-fixes/dimension-unrecognized-subclass-guard", AuditDimensionUnrecognizedSubclass);
        Run("audit-fixes/arc-length-dimension-partial-leader", AuditArcLengthDimensionPartialLeader);
        Run("audit-fixes/auto-register-classes", AuditAutoRegisterClasses);
        Run("audit-fixes/mtext-background-422-432-r2004", AuditMTextBackgroundFixes);
        Run("audit-fixes/hatch-minimal-solid-and-431", AuditHatchFixes);
        Run("audit-fixes/sortents-r2000-and-null-331", AuditSortentsFixes);
        Run("audit-fixes/spatial-filter-inverted-empty-single-matrix", AuditSpatialFilterFixes);
        Run("audit-fixes/layer-and-entity-common-metadata", AuditLayerAndEntityMetadata);
        Run("audit-fixes/handseed-high-ulong", AuditHandseedHighUlong);
        Run("audit-fixes/missing-imagedef-underlaydef-layerstates", AuditMissingDictionaryLookups);
        Run("audit-fixes/proxy-and-surface-opaque-preservation", AuditProxyAndSurfaceOpaque);
        Run("audit-fixes/header-multitag-and-binary-nul", AuditHeaderMultiTagAndBinaryNul);
    }

    private static void AuditBinaryR12HeaderProbe()
    {
        byte[] bytes = RawR12Bytes(RawR12Tags(), true);
        using var stream = new MemoryStream(bytes, false);
        DxfVersion detected = DxfDocument.CheckDxfFileVersion(stream, out bool isBinary);
        Equal(DxfVersion.AutoCad12, detected, "Binary R12 version probe");
        Equal(true, isBinary, "Binary R12 transport flag");
        Equal(0L, stream.Position, "Binary R12 probe restored position");
    }

    private static void AuditMifCjkEscapes()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1018"),
            new(9, "$DWGCODEPAGE"), new(3, "ANSI_1252"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "TEXT"), new(5, "100"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5),
            new(1, @"\M+182A0\M+2A440\M+3B0A1\M+5B1B1\U+0041"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("MIF text fixture failed to load.");
        Equal("\u3042\u4E00\uAC00\u5317A", doc.Entities.Texts.Single().Value, "Decoded MIF + Unicode escapes");
    }

    private static void AuditDwgCodePageNames()
    {
        foreach (var pair in new[]
        {
            ("UTF-8", 65001, "Café 東京"),
            ("ISO8859-1", 28591, "Café"),
            ("ISO8859-15", 28605, "Café €"),
            ("MAC-ROMAN", 10000, "Café"),
            ("ASCII", 20127, "ASCII"),
            ("SJIS", 932, "東京"),
            ("GB2312", 936, "北京"),
            ("BIG5", 950, "台北"),
            ("KSC5601", 949, "서울")
        })
        {
            var encoding = Encoding.GetEncoding(pair.Item2, EncoderFallback.ExceptionFallback, DecoderFallback.ExceptionFallback);
            var tags = new List<DxfTag>
            {
                new(0, "SECTION"), new(2, "HEADER"),
                new(9, "$ACADVER"), new(1, "AC1018"),
                new(9, "$DWGCODEPAGE"), new(3, pair.Item1),
                new(0, "ENDSEC"),
                new(0, "SECTION"), new(2, "ENTITIES"),
                new(0, "TEXT"), new(5, "101"), new(100, "AcDbEntity"), new(8, "0"),
                new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5),
                new(1, pair.Item3),
                new(0, "ENDSEC"), new(0, "EOF")
            };
            byte[] bytes = RawFixtureBytes(tags, false, encoding);
            using var rawStream = new MemoryStream(bytes);
            var raw = DxfRawDocument.Load(rawStream);
            Equal(pair.Item2, raw.EncodingCodePage, "Raw codepage " + pair.Item1);
            using var docStream = new MemoryStream(bytes);
            var doc = DxfDocument.Load(docStream) ?? throw new InvalidOperationException("Failed to load " + pair.Item1);
            Equal(pair.Item3, doc.Entities.Texts.Single().Value, "Decoded text for " + pair.Item1);
        }
    }

    private static void AuditViewportFixes()
    {
        var vp = new Viewport(new Vector2(10, 20), new Vector2(50, 80)) { Elevation = 12.75 };
        Equal(new Vector3(30, 50, 0), vp.Center, "Viewport corner center");
        Equal(40.0, vp.Width, "Viewport full width");
        Equal(60.0, vp.Height, "Viewport full height");

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Entities.Add((Viewport)vp.Clone());
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "Viewport save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Viewport reload failed");
            Near(12.75, loaded.Entities.Viewports.Single().Elevation, "Viewport elevation 146");
        }

        // Group 331 pointing to a non-Layer entity (e.g. a LINE) must not throw InvalidCastException.
        var badFrozenTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "200"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "VIEWPORT"), new(5, "201"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbViewport"),
            new(10, 5.0), new(20, 6.0), new(30, 0.0), new(40, 20.0), new(41, 10.0),
            new(68, (short)2), new(69, (short)2), new(331, "200"), new(146, 3.5),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var badFrozenStream = new MemoryStream(RawFixtureBytes(badFrozenTags, false));
        var loadedBadFrozen = DxfDocument.Load(badFrozenStream) ?? throw new InvalidOperationException("Viewport non-layer 331 failed");
        var loadedVp = loadedBadFrozen.Entities.Viewports.Single();
        Equal(0, loadedVp.FrozenLayers.Count, "Non-layer 331 skipped");
        Near(3.5, loadedVp.Elevation, "Viewport elevation read");
    }

    private static void AuditSplineFixes()
    {
        // 2D spline omitting group 30/31/32/33, with planar normal 210/220/230 and partial group 41 weight.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "SPLINE"), new(5, "300"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"),
            new(210, 0.0), new(220, 1.0), new(230, 0.0),
            new(70, (short)8), new(71, (short)2),
            new(12, 1.0), new(22, 0.5),
            new(13, -1.0), new(23, 0.25),
            new(40, 0.0), new(40, 0.0), new(40, 0.0), new(40, 1.0), new(40, 1.0), new(40, 1.0),
            new(10, 0.0), new(20, 0.0),
            new(10, 5.0), new(20, 10.0), new(41, 0.707),
            new(10, 10.0), new(20, 0.0),
            new(11, 0.0), new(21, 0.0),
            new(11, 10.0), new(21, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("2D spline load failed");
        var spline = doc.Entities.Splines.Single();
        Equal(3, spline.ControlPoints.Length, "2D control point count");
        Equal(new Vector3(5, 10, 0), spline.ControlPoints[1], "2D control point coordinates");
        Equal(2, spline.FitPoints.Count, "2D fit point count");
        Equal((Vector3?)new Vector3(1.0, 0.5, 0.0), spline.StartTangent, "2D start tangent");
        Equal((Vector3?)new Vector3(-1.0, 0.25, 0.0), spline.EndTangent, "2D end tangent");
        Near(1.0, spline.Weights[0], "Partial weight default 0");
        Near(0.707, spline.Weights[1], "Partial weight preserved 1");
        Near(1.0, spline.Weights[2], "Partial weight default 2");
        Equal(Vector3.UnitY, spline.Normal, "Non-helix planar spline normal");

        // Round-trip normal on non-helix spline.
        using var output = new MemoryStream();
        Check(doc.Save(output, false), "Spline normal save failed");
        output.Position = 0;
        var reloaded = DxfDocument.Load(output) ?? throw new InvalidOperationException("Spline normal reload failed");
        Equal(Vector3.UnitY, reloaded.Entities.Splines.Single().Normal, "Round-tripped spline normal");
    }

    private static void AuditDimensionUnrecognizedSubclass()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "DIMENSION"), new(5, "400"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(70, (short)4),
            new(100, "AcDbRadialDimensionLarge"),
            new(13, 1.0), new(23, 2.0), new(33, 0.0),
            new(0, "LINE"), new(5, "401"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 1.0), new(20, 2.0), new(30, 0.0), new(11, 3.0), new(21, 4.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Unrecognized dimension subclass broke load");
        Equal(1, doc.Entities.Lines.Count(), "Entity following unrecognized dimension preserved");
    }

    private static void AuditArcLengthDimensionPartialLeader()
    {
        var arcDim = new ArcLengthDimension(new Vector2(0, 0), 10.0, 0.0, 90.0, 15.0)
        {
            IsPartial = true,
            ArcStartParameter = 0.25,
            ArcEndParameter = 1.25,
            HasLeader = true,
            LeaderPoint1 = new Vector3(12, 12, 0),
            LeaderPoint2 = new Vector3(18, 16, 0)
        };
        var clone = (ArcLengthDimension)arcDim.Clone();
        Equal(true, clone.IsPartial, "Cloned IsPartial");
        Near(0.25, clone.ArcStartParameter, "Cloned ArcStartParameter");
        Near(1.25, clone.ArcEndParameter, "Cloned ArcEndParameter");
        Equal(true, clone.HasLeader, "Cloned HasLeader");
        Equal((Vector3?)new Vector3(12, 12, 0), clone.LeaderPoint1, "Cloned LeaderPoint1");
        Equal((Vector3?)new Vector3(18, 16, 0), clone.LeaderPoint2, "Cloned LeaderPoint2");

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Entities.Add((ArcLengthDimension)arcDim.Clone());
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "ArcLengthDimension save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("ArcLengthDimension reload failed");
            var actual = (ArcLengthDimension)loaded.Entities.Dimensions.Single();
            Equal(true, actual.IsPartial, "Round-trip IsPartial");
            Near(0.25, actual.ArcStartParameter, "Round-trip ArcStartParameter");
            Near(1.25, actual.ArcEndParameter, "Round-trip ArcEndParameter");
            Equal(true, actual.HasLeader, "Round-trip HasLeader");
            Equal((Vector3?)new Vector3(12, 12, 0), actual.LeaderPoint1, "Round-trip LeaderPoint1");
            Equal((Vector3?)new Vector3(18, 16, 0), actual.LeaderPoint2, "Round-trip LeaderPoint2");
        }
    }

    private static void AuditAutoRegisterClasses()
    {
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        doc.Entities.Add(new ArcLengthDimension(Vector2.Zero, 5.0, 0.0, 45.0, 7.0));
        doc.Entities.Add(new Wipeout(0, 0, 10, 10));
        doc.Entities.Add(new Mesh(new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY }, new[] { new[] { 0, 1, 2 } }));
        doc.Entities.Add(new Light());
        doc.Entities.Add(new Ole2Frame(new byte[] { 1, 2, 3, 4 }, Vector3.Zero, new Vector3(5, 5, 0)));
        var pdfDef = new UnderlayPdfDefinition("sample.pdf") { Page = "1" };
        doc.Entities.Add(new Underlay(pdfDef, Vector3.Zero, 1.0));
        using var stream = new MemoryStream();
        Check(doc.Save(stream, false), "Auto-register classes save failed");
        stream.Position = 0;
        var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Auto-register classes reload failed");
        foreach (string expectedClass in new[] { "ARC_DIMENSION", "WIPEOUT", "MESH", "LIGHT", "OLE2FRAME", "PDFUNDERLAY", "PDFDEFINITION" })
        {
            Check(loaded.Classes.Contains(expectedClass), "Missing auto-registered CLASS " + expectedClass);
            Equal((int?)1, loaded.Classes[expectedClass].InstanceCount, "Auto-registered CLASS count " + expectedClass);
        }
    }

    private static void AuditMTextBackgroundFixes()
    {
        // Support 422-429 / 432-439 on read, and allow writing BackgroundFill on AutoCad2004.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1018"),
            new(9, "$DWGCODEPAGE"), new(3, "ANSI_1252"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "MTEXT"), new(5, "500"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbMText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5),
            new(1, "Masked R2004"),
            new(90, 1), new(45, 1.5), new(63, (short)1), new(425, 0x336699), new(435, "Book$Sky"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("MText 425/435 load failed");
        var bg = doc.Entities.MTexts.Single().BackgroundFill ?? throw new InvalidOperationException("MText background missing");
        Equal((int?)0x336699, bg.TrueColor, "Group 425 true color");
        Equal("Book$Sky", bg.ColorName, "Group 435 color name");

        using var output = new MemoryStream();
        Check(doc.Save(output, false), "MText background R2004 save failed");
        output.Position = 0;
        var reloaded = DxfDocument.Load(output) ?? throw new InvalidOperationException("MText background R2004 reload failed");
        Equal((int?)0x336699, reloaded.Entities.MTexts.Single().BackgroundFill!.TrueColor, "R2004 background round-trip");
    }

    private static void AuditHatchFixes()
    {
        // Minimal solid marker 450=0 omitting 451..470 should load cleanly as solid hatch.
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        var path = new HatchBoundaryPath(new HatchBoundaryPath.Edge[]
        {
            new HatchBoundaryPath.Line { Start = Vector2.Zero, End = new Vector2(10, 0) },
            new HatchBoundaryPath.Line { Start = new Vector2(10, 0), End = new Vector2(10, 10) },
            new HatchBoundaryPath.Line { Start = new Vector2(10, 10), End = new Vector2(0, 10) },
            new HatchBoundaryPath.Line { Start = new Vector2(0, 10), End = Vector2.Zero },
        });
        doc.Entities.Add(new Hatch(HatchPattern.Solid, new[] { path }, false));
        using var src = new MemoryStream();
        Check(doc.Save(src, false), "Base hatch save failed");
        src.Position = 0;
        var raw = DxfRawDocument.Load(src);
        var hatchRec = raw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "HATCH");
        var modified = hatchRec.Tags.ToList();
        modified.Add(new DxfTag(450, 0));
        var patched = raw.WithRecord(hatchRec, modified);
        using var patchedStream = new MemoryStream();
        patched.Save(patchedStream, false);
        patchedStream.Position = 0;
        var loaded = DxfDocument.Load(patchedStream) ?? throw new InvalidOperationException("Minimal 450=0 solid hatch failed");
        Equal(1, loaded.Entities.Hatches.Count(), "Minimal 450=0 solid hatch loaded");
    }

    private static void AuditSortentsFixes()
    {
        // R2000 SORTENTSTABLE authoring + reading null/unresolved 331 handles safely.
        var doc = new DxfDocument(DxfVersion.AutoCad2000);
        var line = new Line(Vector3.Zero, Vector3.UnitX);
        doc.Entities.Add(line);
        doc.Objects.CreateSortentsTable(line.Owner.Record, new[] { new DxfSortOrderEntry(line, "10") });
        using var stream = new MemoryStream();
        Check(doc.Save(stream, false), "R2000 sortents save failed");
        stream.Position = 0;
        var raw = DxfRawDocument.Load(stream);
        var sortRec = raw.Sections.Single(s => s.Name == "OBJECTS").Records.Single(r => r.Name == "SORTENTSTABLE");
        var tags = sortRec.Tags.ToList();
        tags.Add(new DxfTag(331, "0"));
        tags.Add(new DxfTag(5, "20"));
        tags.Add(new DxfTag(331, "DEAD"));
        tags.Add(new DxfTag(5, "30"));
        var patched = raw.WithRecord(sortRec, tags);
        using var patchedStream = new MemoryStream();
        patched.Save(patchedStream, false);
        patchedStream.Position = 0;
        var loaded = DxfDocument.Load(patchedStream) ?? throw new InvalidOperationException("SORTENTSTABLE with null/stale 331 failed");
        var table = loaded.Objects.Items.OfType<DxfSortentsTable>().Single();
        Equal(1, table.Entries.Count, "Null and stale 331 entries skipped cleanly");
    }

    private static void AuditSpatialFilterFixes()
    {
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        var block = new Block("SPATIAL_AUDIT", new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) });
        var insert = new Insert(block);
        doc.Entities.Add(insert);
        var filter = new DxfSpatialFilter { IsInverted = true, IsClippingEnabled = true };
        filter.SetBoundary(new[] { new Vector2(-2, -2), new Vector2(2, 2) });
        doc.Objects.SetSpatialFilter(insert, filter);

        // Inverted clip round-trip.
        using var stream = new MemoryStream();
        Check(doc.Save(stream, false), "Inverted spatial filter save failed");
        stream.Position = 0;
        var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Inverted spatial filter reload failed");
        var reloadedFilter = (DxfSpatialFilter)((DxfDictionary)loaded.Entities.Inserts.Single().ExtensionDictionary["ACAD_FILTER"])["SPATIAL"];
        Equal(true, reloadedFilter.IsInverted, "Spatial filter group 290 IsInverted");

        // Single-matrix (12 doubles) + disabled 70=0 empty boundary.
        stream.Position = 0;
        var raw = DxfRawDocument.Load(stream);
        var sfRec = raw.Sections.Single(s => s.Name == "OBJECTS").Records.Single(r => r.Name == "SPATIAL_FILTER");
        var singleTags = sfRec.Tags.ToList();
        int removed = 0;
        for (int i = singleTags.Count - 1; i >= 0 && removed < 12; i--)
        {
            if (singleTags[i].Code == 40) { singleTags.RemoveAt(i); removed++; }
        }
        var singleRaw = raw.WithRecord(sfRec, singleTags);
        using var singleStream = new MemoryStream();
        singleRaw.Save(singleStream, false);
        singleStream.Position = 0;
        var singleLoaded = DxfDocument.Load(singleStream) ?? throw new InvalidOperationException("Single-matrix SPATIAL_FILTER failed");
        var singleFilter = (DxfSpatialFilter)((DxfDictionary)singleLoaded.Entities.Inserts.Single().ExtensionDictionary["ACAD_FILTER"])["SPATIAL"];
        Equal(Matrix4.Identity, singleFilter.ClipBoundaryTransform, "Single-matrix fallback ClipBoundaryTransform");

        var emptyFilter = new DxfSpatialFilter { IsClippingEnabled = false };
        emptyFilter.SetBoundary(Array.Empty<Vector2>());
        Equal(0, emptyFilter.Boundary.Count, "Empty disabled spatial filter boundary");
    }

    private static void AuditLayerAndEntityMetadata()
    {
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        var layer = new Layer("META_LAYER")
        {
            ColorName = "RAL$3000",
            MaterialHandle = "A1B",
            PlotStyleNameHandle = "C2D"
        };
        var layerClone = (Layer)layer.Clone();
        Equal("RAL$3000", layerClone.ColorName, "Cloned layer ColorName");
        Equal("A1B", layerClone.MaterialHandle, "Cloned layer MaterialHandle");
        Equal("C2D", layerClone.PlotStyleNameHandle, "Cloned layer PlotStyleNameHandle");

        var line = new Line(Vector3.Zero, Vector3.UnitX)
        {
            Layer = layer,
            MaterialHandle = "E3F",
            PlotStyleNameType = 3,
            PlotStyleNameHandle = "45A"
        };
        var lineClone = (Line)line.Clone();
        Equal("E3F", lineClone.MaterialHandle, "Cloned entity MaterialHandle");
        Equal((short?)3, lineClone.PlotStyleNameType, "Cloned entity PlotStyleNameType");
        Equal("45A", lineClone.PlotStyleNameHandle, "Cloned entity PlotStyleNameHandle");

        doc.Entities.Add(line);
        foreach (bool binary in new[] { false, true })
        {
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "Metadata save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Metadata reload failed");
            var loadedLayer = loaded.Layers["META_LAYER"];
            Equal("RAL$3000", loadedLayer.ColorName, "Layer 430 ColorName");
            Equal("A1B", loadedLayer.MaterialHandle, "Layer 347 MaterialHandle");
            Equal("C2D", loadedLayer.PlotStyleNameHandle, "Layer 390 PlotStyleNameHandle");
            var loadedLine = loaded.Entities.Lines.Single();
            Equal("E3F", loadedLine.MaterialHandle, "Entity 347 MaterialHandle");
            Equal((short?)3, loadedLine.PlotStyleNameType, "Entity 380 PlotStyleNameType");
            Equal("45A", loadedLine.PlotStyleNameHandle, "Entity 390 PlotStyleNameHandle");
        }
    }

    private static void AuditHandseedHighUlong()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$HANDSEED"), new(5, "FFFFFFFFFFFFFF01"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "100"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("High ulong $HANDSEED threw");
        Equal("FFFFFFFFFFFFFF01", doc.DrawingVariables.HandleSeed, "High ulong $HANDSEED preserved");
    }

    private static void AuditMissingDictionaryLookups()
    {
        // Missing IMAGEDEF and UNDERLAYDEFINITION handles must not throw KeyNotFoundException.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "IMAGE"), new(5, "600"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRasterImage"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 0.0), new(22, 1.0), new(32, 0.0), new(13, 10.0), new(23, 10.0),
            new(340, "DEAD1"),
            new(0, "PDFUNDERLAY"), new(5, "601"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbUnderlayReference"),
            new(340, "DEAD2"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "LINE"), new(5, "602"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 5.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Missing IMAGEDEF/UNDERLAYDEFINITION threw");
        Equal(0, doc.Entities.Images.Count(), "Orphaned IMAGE skipped");
        Equal(0, doc.Entities.Underlays.Count(), "Orphaned UNDERLAY skipped");
        Equal(1, doc.Entities.Lines.Count(), "Valid LINE preserved alongside orphaned image/underlay");

        // Empty ACAD_LAYERSTATES extension dictionary on LAYER table must not throw ArgumentOutOfRangeException.
        var emptyLayerStatesTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(9, "$HANDSEED"), new(5, "1000"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "LAYER"), new(5, "2"), new(102, "{ACAD_XDICTIONARY"), new(360, "900"), new(102, "}"),
            new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LAYER"), new(5, "10"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "0"), new(70, (short)0), new(62, (short)7), new(6, "Continuous"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(0, "DICTIONARY"), new(5, "900"), new(330, "2"), new(100, "AcDbDictionary"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var lsInput = new MemoryStream(RawFixtureBytes(emptyLayerStatesTags, false));
        var lsDoc = DxfDocument.Load(lsInput) ?? throw new InvalidOperationException("Empty ACAD_LAYERSTATES dictionary threw");
        Equal(0, lsDoc.Layers.StateManager.Count, "Empty ACAD_LAYERSTATES loaded cleanly");
    }

    private static void AuditProxyAndSurfaceOpaque()
    {
        foreach (var pair in new[]
        {
            ("ACAD_PROXY_ENTITY", "AcDbProxyEntity"),
            ("ACAD_ZOMBIE_ENTITY", "AcDbZombieEntity"),
            ("SURFACE", "AcDbSurface"),
            ("PLANESURFACE", "AcDbPlaneSurface"),
            ("EXTRUDEDSURFACE", "AcDbExtrudedSurface"),
            ("LOFTEDSURFACE", "AcDbLoftedSurface"),
            ("REVOLVEDSURFACE", "AcDbRevolvedSurface"),
            ("SWEPTSURFACE", "AcDbSweptSurface")
        })
        {
            var seed = new DxfDocument(DxfVersion.AutoCad2018);
            var line = new Line(Vector3.Zero, Vector3.UnitX);
            seed.Entities.Add(line);
            using var seedStream = new MemoryStream();
            Check(seed.Save(seedStream, false), "Seed save failed");
            seedStream.Position = 0;
            var raw = DxfRawDocument.Load(seedStream);
            var lineRec = raw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "LINE");
            var all = raw.Tags.ToList();
            all.InsertRange(lineRec.EndTagIndex, new DxfTag[]
            {
                new(0, pair.Item1), new(5, "F777"), new(330, line.Owner.Record.Handle),
                new(100, "AcDbEntity"), new(8, "0"),
                new(100, pair.Item2), new(90, 42)
            });
            var patched = DxfRawDocument.Create(all);
            using var input = new MemoryStream();
            patched.Save(input, false);
            input.Position = 0;
            var loaded = DxfDocument.Load(input) ?? throw new InvalidOperationException("Failed to preserve " + pair.Item1);
            var opaque = loaded.Entities.OpaqueEntities.Single();
            Equal(pair.Item1, opaque.CodeName, "Preserved opaque code name " + pair.Item1);
        }
    }

    private static void AuditHeaderMultiTagAndBinaryNul()
    {
        // Multi-tag custom header variable must not cause InvalidCastException in ReadHeader.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$CUSTOM_MULTI"), new(70, (short)1), new(71, (short)2), new(40, 3.5),
            new(9, "$CUSTOM_AFTER"), new(1, "ENDSEC"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "700"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 2.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Multi-tag custom header / string ENDSEC failed");
        Check(doc.DrawingVariables.TryGetCustomVariable("$CUSTOM_AFTER", out var afterVar), "Custom variable after multi-tag missing");
        Equal("ENDSEC", (string)afterVar.Value, "String value ENDSEC did not prematurely end HEADER");

        // BinaryCodeValueWriter.WriteString strips embedded NUL bytes instead of corrupting framing.
        using var binStream = new MemoryStream();
        object writer = NewCodeWriter(binStream, true);
        Invoke(writer, "Write", (short)1, "abc\0def");
        Invoke(writer, "Write", (short)0, "EOF");
        Invoke(writer, "Flush");
        binStream.Position = 0;
        object reader = NewCodeReader(binStream, true);
        Invoke(reader, "Next");
        Equal("abcdef", (string)Invoke(reader, "ReadString")!, "Binary WriteString stripped embedded NUL");
        Invoke(reader, "Next");
        Equal("EOF", (string)Invoke(reader, "ReadString")!, "Following record aligned after NUL sanitization");
    }
}
