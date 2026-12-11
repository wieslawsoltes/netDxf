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
        Run("audit-fixes/round3-rotated-dim-direct-subclass", AuditRotatedDimensionDirectSubclass);
        Run("audit-fixes/round3-layerstate-multi-layer-and-unicode", AuditLayerStateDoubleMoveNextAndDecode);
        Run("audit-fixes/round3-linetype-optional-group74", AuditLinetypeOptionalGroup74);
        Run("audit-fixes/round3-text-omitted-height-width-bitwise71", AuditTextOmittedHeightWidthScaleAndFlags);
        Run("audit-fixes/round3-unguarded-dictionary-lookups", AuditUnguardedDictionaryLookups);
        Run("audit-fixes/round3-root-dictionary-selection", AuditRootDictionarySelection);
        Run("audit-fixes/round3-triangular-solid-trace-3dface", AuditTriangularSolidTraceFace3d);
        Run("audit-fixes/round3-malformed-degenerate-guards", AuditMalformedDegenerateGuards);
        Run("audit-fixes/round3-writer-encoding-sanitization-wipeout", AuditWriterEncodingSanitizationAndWipeout);
        Run("audit-fixes/round3-codepage-aliases-and-opaque-entity", AuditCodePageAliasesAndOpaqueEntityEncoding);
        Run("audit-fixes/round3-viewport-and-layout-optional-tags", AuditViewportAndLayoutOptionalTags);
        Run("audit-fixes/round3-dimassoc-and-entity-optional-tags", AuditDimAssocHeaderAndEntityOptionalTags);
        Run("audit-fixes/round3-consistency-fixes", AuditConsistencyFixes);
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

    private static void AuditRotatedDimensionDirectSubclass()
    {
        // DIMENSION emitting 100 / AcDbRotatedDimension without AcDbAlignedDimension.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "DIMENSION"), new(5, "800"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(70, (short)0),
            new(100, "AcDbRotatedDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(50, 30.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Direct AcDbRotatedDimension load failed");
        var dim = doc.Entities.Dimensions.Single();
        Check(dim is LinearDimension, "Expected LinearDimension for direct AcDbRotatedDimension");
        var linear = (LinearDimension)dim;
        Near(30.0, linear.Rotation, "Direct AcDbRotatedDimension rotation");
        Near(10.0, linear.SecondReferencePoint.X, "Direct AcDbRotatedDimension second ref X");
    }

    private static void AuditLayerStateDoubleMoveNextAndDecode()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1018"),
            new(9, "$DWGCODEPAGE"), new(3, "ANSI_1252"), new(9, "$HANDSEED"), new(5, "1000"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "LTYPE"), new(5, "5"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "LTYPE"), new(5, "14"), new(330, "5"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLinetypeTableRecord"),
            new(2, "Continuous"), new(70, (short)0), new(3, "Solid"), new(72, (short)65), new(73, (short)0), new(40, 0.0),
            new(0, "LTYPE"), new(5, "15"), new(330, "5"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLinetypeTableRecord"),
            new(2, @"Dash\U+00E9"), new(70, (short)0), new(3, ""), new(72, (short)65), new(73, (short)0), new(40, 0.0),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "LAYER"), new(5, "2"), new(102, "{ACAD_XDICTIONARY"), new(360, "900"), new(102, "}"),
            new(100, "AcDbSymbolTable"), new(70, (short)3),
            new(0, "LAYER"), new(5, "10"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "0"), new(70, (short)0), new(62, (short)7), new(6, "Continuous"),
            new(0, "LAYER"), new(5, "11"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, @"Caf\U+00E9"), new(70, (short)0), new(62, (short)1), new(6, "Continuous"),
            new(0, "LAYER"), new(5, "12"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "Walls"), new(70, (short)0), new(62, (short)2), new(6, "Continuous"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(0, "DICTIONARY"), new(5, "900"), new(330, "2"), new(100, "AcDbDictionary"),
            new(3, "ACAD_LAYERSTATES"), new(360, "901"),
            new(0, "DICTIONARY"), new(5, "901"), new(330, "900"), new(100, "AcDbDictionary"),
            new(3, "StateAll"), new(350, "902"),
            new(0, "XRECORD"), new(5, "902"), new(330, "901"), new(100, "AcDbXrecord"), new(280, (short)1),
            new(91, 255),
            new(8, "0"), new(62, (short)7), new(6, "Continuous"),
            new(8, @"Caf\U+00E9"), new(62, (short)1), new(6, @"Dash\U+00E9"),
            new(8, "Walls"), new(62, (short)2), new(6, "Continuous"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("LayerState load failed");
        var state = doc.Layers.StateManager["StateAll"] ?? throw new InvalidOperationException("StateAll missing");
        Equal(3, state.Properties.Count, "All three group-8 layer state entries must be read");
        Check(state.Properties.ContainsKey("0"), "Layer 0 present in layer state");
        Check(state.Properties.ContainsKey("Café"), "Decoded Café layer present in layer state");
        Check(state.Properties.ContainsKey("Walls"), "Third layer Walls not skipped by double MoveNext");
        Equal("Dashé", state.Properties["Café"].LinetypeName, "Decoded non-ASCII linetype in layer state");
    }

    private static void AuditLinetypeOptionalGroup74()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "LTYPE"), new(5, "5"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LTYPE"), new(5, "20"), new(330, "5"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLinetypeTableRecord"),
            new(2, "NO_G74"), new(70, (short)0), new(3, "Dash gap without 74"),
            new(72, (short)65), new(73, (short)2), new(40, 1.5),
            new(49, 1.0), new(49, -0.5),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Linetype without group 74 failed");
        var ltype = doc.Linetypes["NO_G74"] ?? throw new InvalidOperationException("NO_G74 linetype missing");
        Equal(2, ltype.Segments.Count, "Both simple segments parsed without group 74");
        Near(1.0, ltype.Segments[0].Length, "First segment length");
        Near(-0.5, ltype.Segments[1].Length, "Second segment length");
    }

    private static void AuditTextOmittedHeightWidthScaleAndFlags()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$TEXTSIZE"), new(40, 3.25),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "STYLE"), new(5, "3"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "STYLE"), new(5, "30"), new(330, "3"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbTextStyleTableRecord"),
            new(2, "FIXED_STYLE"), new(70, (short)0), new(40, 5.5), new(41, 1.0), new(50, 0.0), new(71, (short)0), new(42, 5.5), new(3, "txt"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "40"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"),
            new(2, "ATT_BLK"), new(70, (short)2), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTDEF"), new(5, "41"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(1, "DEF"), new(41, 500.0), new(71, (short)7),
            new(100, "AcDbAttributeDefinition"), new(3, "Prompt"), new(2, "TAG1"), new(70, (short)0),
            new(0, "ENDBLK"), new(5, "42"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "TEXT"), new(5, "50"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(1, "NoHeight"), new(7, "FIXED_STYLE"), new(41, 0.001), new(71, (short)7),
            new(0, "MTEXT"), new(5, "51"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbMText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(1, "MTextNoHeight"),
            new(0, "INSERT"), new(5, "52"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(66, (short)1), new(2, "ATT_BLK"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "53"), new(100, "AcDbEntity"), new(8, "0"), new(48, -2.0),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(1, "VAL"), new(41, 0.002), new(71, (short)7),
            new(100, "AcDbAttribute"), new(2, "TAG1"), new(70, (short)0),
            new(0, "SEQEND"), new(5, "54"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Omitted text height/width/flags fixture failed");
        var text = doc.Entities.Texts.Single();
        Near(5.5, text.Height, "TEXT omitted height fell back to style.Height");
        Near(0.01, text.WidthFactor, "TEXT widthFactor clamped to 0.01");
        Equal(true, text.IsBackward, "TEXT bitwise 71 backward");
        Equal(true, text.IsUpsideDown, "TEXT bitwise 71 upside-down");

        var mtext = doc.Entities.MTexts.Single();
        Near(3.25, mtext.Height, "MTEXT omitted height fell back to $TEXTSIZE");

        var attDef = doc.Blocks["ATT_BLK"].AttributeDefinitions["TAG1"];
        Near(3.25, attDef.Height, "ATTDEF omitted height fell back to $TEXTSIZE");
        Near(100.0, attDef.WidthFactor, "ATTDEF widthFactor clamped to 100.0");
        Equal(true, attDef.IsBackward, "ATTDEF bitwise 71 backward");
        Equal(true, attDef.IsUpsideDown, "ATTDEF bitwise 71 upside-down");

        var attrib = doc.Entities.Inserts.Single().Attributes.Single();
        Near(3.25, attrib.Height, "ATTRIB omitted height fell back to $TEXTSIZE");
        Near(0.01, attrib.WidthFactor, "ATTRIB widthFactor clamped to 0.01");
        Near(1.0, attrib.LinetypeScale, "ATTRIB non-positive linetypeScale fell back to 1.0");
        Equal(true, attrib.IsBackward, "ATTRIB bitwise 71 backward");
        Equal(true, attrib.IsUpsideDown, "ATTRIB bitwise 71 upside-down");
    }

    private static void AuditUnguardedDictionaryLookups()
    {
        // Duplicate blocks, missing nested insert block, duplicate BLOCK_RECORD 340, orphaned GROUP/IMAGEDEF/PDFDEFINITION.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "1"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "BLOCK_RECORD"), new(5, "10"), new(330, "1"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"),
            new(2, "*Model_Space"), new(340, "99"),
            new(0, "BLOCK_RECORD"), new(5, "11"), new(330, "1"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"),
            new(2, "DUP_LAYOUT_PTR"), new(340, "99"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "20"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"),
            new(2, "DUP_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "INSERT"), new(5, "21"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockReference"),
            new(2, "MISSING_NESTED_BLK"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "22"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "BLOCK"), new(5, "23"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"),
            new(2, "DUP_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "24"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(0, "GROUP"), new(5, "300"), new(330, "DEAD1"), new(100, "AcDbGroup"), new(300, "Orphan"), new(70, (short)0), new(71, (short)1),
            new(0, "IMAGEDEF"), new(5, "301"), new(330, "DEAD1"), new(100, "AcDbRasterImageDef"), new(1, "img.png"), new(10, 10.0), new(20, 10.0), new(11, 1.0), new(21, 1.0),
            new(0, "PDFDEFINITION"), new(5, "302"), new(330, "DEAD1"), new(100, "AcDbUnderlayDefinition"), new(1, "doc.pdf"), new(2, "1"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Unguarded dictionary lookup fixture failed");
        Check(doc.Blocks.Contains("DUP_BLK"), "First duplicate block kept");
        Check(doc.Blocks.Contains("MISSING_NESTED_BLK"), "Missing nested insert block created safely");
        Equal(0, doc.Groups.Count, "Orphaned group skipped");
        Equal(0, doc.ImageDefinitions.Count, "Orphaned image definition skipped");
        Equal(0, doc.UnderlayPdfDefinitions.Count, "Orphaned PDF definition skipped");
    }

    private static void AuditRootDictionarySelection()
    {
        // Extension dictionary (330=200) appears BEFORE root dictionary (330=0).
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(9, "$HANDSEED"), new(5, "1000"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "200"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "500"), new(330, "200"), new(100, "AcDbDictionary"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_GROUP"), new(350, "D"),
            new(0, "DICTIONARY"), new(5, "D"), new(330, "C"), new(100, "AcDbDictionary"),
            new(3, "MY_GROUP"), new(350, "E"),
            new(0, "GROUP"), new(5, "E"), new(330, "D"), new(100, "AcDbGroup"),
            new(300, "Desc"), new(70, (short)0), new(71, (short)1), new(340, "200"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Reordered root dictionary fixture failed");
        Equal("C", doc.NamedObjects.Handle, "Root dictionary with owner 0 selected over earlier non-root dictionary");
        Equal("D", doc.Groups.Handle, "ACAD_GROUP handle resolved from true root dictionary");
        Check(doc.Groups.Contains("MY_GROUP"), "Group under reordered root dictionary loaded");
    }

    private static void AuditTriangularSolidTraceFace3d()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "SOLID"), new(5, "600"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbTrace"),
            new(10, 1.0), new(20, 2.0), new(30, 0.0),
            new(11, 4.0), new(21, 2.0), new(31, 0.0),
            new(12, 2.5), new(22, 6.0), new(32, 0.0),
            new(0, "TRACE"), new(5, "601"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbTrace"),
            new(10, 1.0), new(20, 2.0), new(30, 0.0),
            new(11, 4.0), new(21, 2.0), new(31, 0.0),
            new(12, 2.5), new(22, 6.0), new(32, 0.0),
            new(0, "3DFACE"), new(5, "602"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbFace"),
            new(10, 1.0), new(20, 2.0), new(30, 3.0),
            new(11, 4.0), new(21, 2.0), new(31, 3.0),
            new(12, 2.5), new(22, 6.0), new(32, 5.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Triangular SOLID/TRACE/3DFACE failed");
        var solid = doc.Entities.Solids.Single();
        Equal(solid.ThirdVertex, solid.FourthVertex, "Triangular SOLID FourthVertex == ThirdVertex");
        var trace = doc.Entities.Traces.Single();
        Equal(trace.ThirdVertex, trace.FourthVertex, "Triangular TRACE FourthVertex == ThirdVertex");
        var face = doc.Entities.Faces3D.Single();
        Equal(face.ThirdVertex, face.FourthVertex, "Triangular 3DFACE FourthVertex == ThirdVertex");
    }

    private static void AuditMalformedDegenerateGuards()
    {
        // Collinear IMAGE, out-of-range IMAGE/UNDERLAY sliders, zero-radius ARC_DIMENSION,
        // negative/2D MLINE & MLINESTYLE, custom header vector without 20, zero pixel IMAGEDEF, unclosed 102, truncated ACDSDATA.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$CUSTOM_XONLY"), new(10, 42.0),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // Collinear IMAGE (skipped)
            new(0, "IMAGE"), new(5, "700"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRasterImage"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 2.0), new(22, 0.0), new(32, 0.0),
            new(13, 10.0), new(23, 10.0), new(340, "800"),
            // Valid IMAGE with out-of-range brightness/contrast/fade
            new(0, "IMAGE"), new(5, "701"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRasterImage"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 0.0), new(22, 1.0), new(32, 0.0),
            new(13, 10.0), new(23, 10.0), new(340, "800"),
            new(281, (short)-5), new(282, (short)150), new(283, (short)200),
            // PDFUNDERLAY with out-of-range contrast/fade
            new(0, "PDFUNDERLAY"), new(5, "702"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbUnderlayReference"),
            new(340, "801"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(281, (short)5), new(282, (short)99),
            // Zero-radius ARC_DIMENSION (skipped)
            new(0, "ARC_DIMENSION"), new(5, "703"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(10, 5.0), new(20, 5.0), new(30, 0.0), new(70, (short)0),
            new(100, "AcDbArcDimension"),
            new(13, 1.0), new(23, 1.0), new(33, 0.0),
            new(14, 1.0), new(24, 1.0), new(34, 0.0),
            new(15, 1.0), new(25, 1.0), new(35, 0.0),
            // MLINE with missing Z and 1 vertex
            new(0, "MLINE"), new(5, "704"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbMline"),
            new(2, "BAD_MLS"), new(40, 1.0), new(70, (short)0), new(71, (short)1), new(72, (short)1), new(73, (short)1),
            new(11, 0.0), new(21, 0.0), new(12, 1.0), new(22, 0.0), new(13, 0.0), new(23, 1.0),
            new(74, (short)0), new(75, (short)0),
            new(0, "LINE"), new(5, "706"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 3.0), new(21, 4.0), new(31, 0.0),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_IMAGE_DICT"), new(350, "D1"),
            new(3, "ACAD_PDFDEFINITIONS"), new(350, "D2"),
            new(0, "DICTIONARY"), new(5, "D1"), new(330, "C"), new(100, "AcDbDictionary"),
            new(3, "ZERO_IMG"), new(350, "800"),
            new(0, "DICTIONARY"), new(5, "D2"), new(330, "C"), new(100, "AcDbDictionary"),
            new(3, "MY_PDF"), new(350, "801"),
            // IMAGEDEF with zero width/height/pixel sizes and unclosed {ACAD_REACTORS
            new(0, "IMAGEDEF"), new(5, "800"), new(330, "D1"), new(100, "AcDbRasterImageDef"),
            new(1, "zero.png"), new(10, 0.0), new(20, 0.0), new(11, 0.0), new(21, 0.0),
            new(102, "{ACAD_REACTORS"), new(330, "D1"),
            new(0, "PDFDEFINITION"), new(5, "801"), new(330, "D2"), new(100, "AcDbUnderlayDefinition"),
            new(1, "sample.pdf"), new(2, "1"),
            // MLINESTYLE with mismatched element tags
            new(0, "MLINESTYLE"), new(5, "802"), new(330, "C"), new(100, "AcDbMlineStyle"),
            new(2, "BAD_MLS"), new(71, (short)2), new(49, 0.5),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ACDSDATA"),
            new(0, "ACDSSCHEMA"), new(1, "truncated"),
            new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Malformed/degenerate guard fixture failed");
        Equal(1, doc.Entities.Images.Count(), "Collinear IMAGE skipped, valid clamped IMAGE retained");
        var img = doc.Entities.Images.Single();
        Equal((short)0, img.Brightness, "IMAGE brightness clamped to 0");
        Equal((short)100, img.Contrast, "IMAGE contrast clamped to 100");
        Equal((short)100, img.Fade, "IMAGE fade clamped to 100");

        var underlay = doc.Entities.Underlays.Single();
        Equal((short)20, underlay.Contrast, "UNDERLAY contrast clamped to 20");
        Equal((short)80, underlay.Fade, "UNDERLAY fade clamped to 80");

        Equal(0, doc.Entities.Dimensions.Count(), "Zero-radius ARC_DIMENSION skipped");
        Equal(1, doc.Entities.MLines.Count(), "2D MLINE loaded safely");
        Check(doc.DrawingVariables.TryGetCustomVariable("$CUSTOM_XONLY", out var xOnly), "Scalar group 10 custom header loaded");
        Near(42.0, (double)xOnly.Value, "Scalar group 10 custom header value");
        Check(doc.Entities.Lines.Any(), "Valid LINE after unclosed 102 loaded");
    }

    private static void AuditWriterEncodingSanitizationAndWipeout()
    {
        var doc = new DxfDocument(DxfVersion.AutoCad2004);
        doc.Comments.Clear();
        doc.Comments.Add("Line1\r\nLine2\0End\nLine3");
        var dimStyle = new DimensionStyle("CaféStyle");
        doc.DimensionStyles.Add(dimStyle);
        doc.Entities.Add(new Leader(new[] { Vector2.Zero, new Vector2(10, 5) }, dimStyle));
        var imgDef = new ImageDefinition("IMG_UNICODE", "café_image.png", 100, 96, 100, 96, netDxf.Units.ImageResolutionUnits.Inches);
        doc.Entities.Add(new Image(imgDef, Vector3.Zero, 10, 10));
        doc.Entities.Add(new MText("Bg")
        {
            BackgroundFill = new MTextBackgroundFill
            {
                Flags = MTextBackgroundFillFlags.UseDrawingWindowColor,
                ColorName = "BookCafé"
            }
        });
        // Degenerate zero-size wipeout must not produce NaN.
        doc.Entities.Add(new Wipeout(new Vector2(5, 5), new Vector2(5, 5)));

        using var stream = new MemoryStream();
        Check(doc.Save(stream, false), "R2004 encoding/sanitization/wipeout save failed");
        string asciiText = Encoding.ASCII.GetString(stream.ToArray());
        Check(!asciiText.Contains("NaN"), "Degenerate wipeout emitted NaN");
        Check(!asciiText.Contains("\0"), "Output contains unescaped NUL byte");

        stream.Position = 0;
        var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("R2004 encoding/sanitization reload failed");
        Equal(3, loaded.Comments.Count, "Multi-line comment split into 3 group-999 records");
        Equal("Line2End", loaded.Comments[1], "NUL stripped from comment line");
        Equal("CaféStyle", loaded.Entities.Leaders.Single().Style.Name, "Leader non-ASCII style name round-tripped on R2004");
        Equal("café_image.png", loaded.ImageDefinitions["IMG_UNICODE"].File, "ImageDefinition non-ASCII file round-tripped on R2004");
        Equal("BookCafé", loaded.Entities.MTexts.Single().BackgroundFill!.ColorName, "MTextBackgroundFill non-ASCII ColorName round-tripped on R2004");
    }

    private static void AuditCodePageAliasesAndOpaqueEntityEncoding()
    {
        foreach (var pair in new[]
        {
            ("ISO-8859-1", 28591, "Café"),
            ("ISO-8859-2", 28592, "Zażółć"),
            ("ISO-8859-15", 28605, "Café €"),
            ("ISO-8859-11", 874, "ภาษาไทย"),
            ("DOS437", 437, "Grüße"),
            ("DOS850", 850, "Café")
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
                new(0, "TEXT"), new(5, "901"), new(100, "AcDbEntity"), new(8, "0"),
                new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5),
                new(1, pair.Item3),
                new(0, "ENDSEC"), new(0, "EOF")
            };
            byte[] bytes = RawFixtureBytes(tags, false, encoding);
            using var rawStream = new MemoryStream(bytes);
            var raw = DxfRawDocument.Load(rawStream);
            Equal(pair.Item2, raw.EncodingCodePage, "CodePage alias " + pair.Item1);
            using var docStream = new MemoryStream(bytes);
            var doc = DxfDocument.Load(docStream) ?? throw new InvalidOperationException("Failed to load " + pair.Item1);
            Equal(pair.Item3, doc.Entities.Texts.Single().Value, "Decoded text for " + pair.Item1);
        }

        // DxfOpaqueEntity on R2004 with non-ASCII private string encoded via legacy codepage.
        var seed = new DxfDocument(DxfVersion.AutoCad2004);
        var line = new Line(Vector3.Zero, Vector3.UnitX);
        seed.Entities.Add(line);
        using var seedStream = new MemoryStream();
        Check(seed.Save(seedStream, false), "R2004 opaque seed save failed");
        seedStream.Position = 0;
        var seedRaw = DxfRawDocument.Load(seedStream);
        var lineRec = seedRaw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "LINE");
        var allTags = seedRaw.Tags.ToList();
        allTags.InsertRange(lineRec.EndTagIndex, new DxfTag[]
        {
            new(0, "ACAD_PROXY_ENTITY"), new(5, "F888"), new(330, line.Owner.Record.Handle),
            new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbProxyEntity"), new(1, "Café")
        });
        var patched = DxfRawDocument.Create(allTags);
        using var opaqueIn = new MemoryStream();
        patched.Save(opaqueIn, false);
        opaqueIn.Position = 0;
        var loaded = DxfDocument.Load(opaqueIn) ?? throw new InvalidOperationException("R2004 opaque entity load failed");
        using var opaqueOut = new MemoryStream();
        Check(loaded.Save(opaqueOut, false), "R2004 opaque entity save failed");
        opaqueOut.Position = 0;
        var reloaded = DxfDocument.Load(opaqueOut) ?? throw new InvalidOperationException("R2004 opaque entity reload failed");
        var opaque = reloaded.Entities.OpaqueEntities.Single();
        Equal("Café", (string)opaque.SourceTags.Single(t => t.Code == 1).Value, "R2004 opaque entity non-ASCII private tag preserved in ANSI_1252");
    }

    private static void AuditViewportAndLayoutOptionalTags()
    {
        var vp = new Viewport(new Vector2(0, 0), new Vector2(100, 80))
        {
            PlotStyleSheet = "monochrome.ctb",
            UcsPerViewport = 1,
            DisplayUcsIconAtOrigin = 2,
            UcsOrthographicType = 3,
            NamedUcsHandle = "A1",
            BaseUcsHandle = "A2",
            RenderMode = 4,
            ShadePlotMode = 2,
            ShadePlotHandle = "B1",
            BackgroundHandle = "B2",
            VisualStyleHandle = "B3",
            DefaultLightingOn = true,
            DefaultLightingType = 1,
            Brightness = 12.5,
            Contrast = 25.0
        };
        var vpClone = (Viewport)vp.Clone();
        Equal("monochrome.ctb", vpClone.PlotStyleSheet, "Cloned Viewport PlotStyleSheet");
        Equal((short?)1, vpClone.UcsPerViewport, "Cloned Viewport UcsPerViewport");
        Equal((short?)4, vpClone.RenderMode, "Cloned Viewport RenderMode");
        Equal((bool?)true, vpClone.DefaultLightingOn, "Cloned Viewport DefaultLightingOn");
        Near(12.5, vpClone.Brightness!.Value, "Cloned Viewport Brightness");

        var layout = new Layout("Sheet_Opt")
        {
            ControlFlags = 2,
            UcsOrthographicType = 5,
            LastActiveViewportHandle = "C1",
            NamedUcsHandle = "C2",
            BaseUcsHandle = "C3"
        };
        var layoutClone = (Layout)layout.Clone("Sheet_Opt_Copy");
        Equal((short?)2, layoutClone.ControlFlags, "Cloned Layout ControlFlags");
        Equal((short)5, layoutClone.UcsOrthographicType, "Cloned Layout UcsOrthographicType");
        Equal("C1", layoutClone.LastActiveViewportHandle, "Cloned Layout LastActiveViewportHandle");
        Equal("C2", layoutClone.NamedUcsHandle, "Cloned Layout NamedUcsHandle");
        Equal("C3", layoutClone.BaseUcsHandle, "Cloned Layout BaseUcsHandle");

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Entities.Add((Viewport)vp.Clone());
            doc.Layouts.Add((Layout)layout.Clone("Sheet_RT"));
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "Viewport/Layout optional tags save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Viewport/Layout optional tags reload failed");

            var actualVp = loaded.Entities.Viewports.Single();
            Equal("monochrome.ctb", actualVp.PlotStyleSheet, "Viewport 1 PlotStyleSheet");
            Equal((short?)1, actualVp.UcsPerViewport, "Viewport 71 UcsPerViewport");
            Equal((short?)2, actualVp.DisplayUcsIconAtOrigin, "Viewport 74 DisplayUcsIconAtOrigin");
            Equal((short?)3, actualVp.UcsOrthographicType, "Viewport 79 UcsOrthographicType");
            Equal("A1", actualVp.NamedUcsHandle, "Viewport 345 NamedUcsHandle");
            Equal("A2", actualVp.BaseUcsHandle, "Viewport 346 BaseUcsHandle");
            Equal((short?)4, actualVp.RenderMode, "Viewport 281 RenderMode");
            Equal((short?)2, actualVp.ShadePlotMode, "Viewport 170 ShadePlotMode");
            Equal("B1", actualVp.ShadePlotHandle, "Viewport 333 ShadePlotHandle");
            Equal("B2", actualVp.BackgroundHandle, "Viewport 332 BackgroundHandle");
            Equal("B3", actualVp.VisualStyleHandle, "Viewport 348 VisualStyleHandle");
            Equal((bool?)true, actualVp.DefaultLightingOn, "Viewport 292 DefaultLightingOn");
            Equal((short?)1, actualVp.DefaultLightingType, "Viewport 282 DefaultLightingType");
            Near(12.5, actualVp.Brightness!.Value, "Viewport 141 Brightness");
            Near(25.0, actualVp.Contrast!.Value, "Viewport 142 Contrast");

            var actualLayout = loaded.Layouts["Sheet_RT"];
            Equal((short?)2, actualLayout.ControlFlags, "Layout 70 ControlFlags");
            Equal((short)5, actualLayout.UcsOrthographicType, "Layout 76 UcsOrthographicType");
            Equal("C1", actualLayout.LastActiveViewportHandle, "Layout 331 LastActiveViewportHandle");
            Equal("C2", actualLayout.NamedUcsHandle, "Layout 345 NamedUcsHandle");
            Equal("C3", actualLayout.BaseUcsHandle, "Layout 346 BaseUcsHandle");
        }

        // Verify R2000 gates R2007+ Viewport tags cleanly.
        var docR2000 = new DxfDocument(DxfVersion.AutoCad2000);
        docR2000.Entities.Add((Viewport)vp.Clone());
        using var r2000Stream = new MemoryStream();
        Check(docR2000.Save(r2000Stream, false), "Viewport R2000 save failed");
        r2000Stream.Position = 0;
        var rawR2000 = DxfRawDocument.Load(r2000Stream);
        var vpRec = rawR2000.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r =>
            r.Name == "VIEWPORT" && r.Tags.Any(t => t.Code == 1 && (string)t.Value == "monochrome.ctb"));
        Check(!vpRec.Tags.Any(t => t.Code is 281 or 292 or 282 or 141 or 142 or 332 or 333 or 348 or 170), "R2007+/R2004+ Viewport tags omitted on R2000");
    }

    private static void AuditDimAssocHeaderAndEntityOptionalTags()
    {
        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.DrawingVariables.AddCustomVariable(new HeaderVariable("$DIMASSOC", 280, (short)2));

            var text = new Text("Thick", Vector3.Zero, 2.5) { Thickness = 1.75 };
            Equal(1.75, ((Text)text.Clone()).Thickness, "Cloned Text.Thickness");
            doc.Entities.Add(text);

            var imgDef = new ImageDefinition("CLIP_INV", "clip.png", 10, 96, 10, 96, netDxf.Units.ImageResolutionUnits.Inches);
            var img = new Image(imgDef, Vector3.Zero, 10, 10) { Clipping = true, ClipModeInverted = true };
            Equal(true, ((Image)img.Clone()).ClipModeInverted, "Cloned Image.ClipModeInverted");
            doc.Entities.Add(img);

            var wipeout = new Wipeout(0, 0, 10, 10) { ClipModeInverted = true };
            Equal(true, ((Wipeout)wipeout.Clone()).ClipModeInverted, "Cloned Wipeout.ClipModeInverted");
            doc.Entities.Add(wipeout);

            var leader = new Leader(new[] { Vector2.Zero, new Vector2(10, 5) })
            {
                HooklineDirection = 1,
                AnnotationHeight = 3.5,
                AnnotationWidth = 12.0,
                BlockOffset = new Vector3(1.0, 2.0, 3.0)
            };
            var leaderClone = (Leader)leader.Clone();
            Equal((short)1, leaderClone.HooklineDirection, "Cloned Leader.HooklineDirection");
            Near(3.5, leaderClone.AnnotationHeight!.Value, "Cloned Leader.AnnotationHeight");
            Near(12.0, leaderClone.AnnotationWidth!.Value, "Cloned Leader.AnnotationWidth");
            Equal((Vector3?)new Vector3(1.0, 2.0, 3.0), leaderClone.BlockOffset, "Cloned Leader.BlockOffset");
            doc.Entities.Add(leader);

            var radDim = new RadialDimension(Vector2.Zero, new Vector2(5, 0)) { LeaderLength = 2.25 };
            Near(2.25, ((RadialDimension)radDim.Clone()).LeaderLength, "Cloned RadialDimension.LeaderLength");
            doc.Entities.Add(radDim);

            var diaDim = new DiametricDimension(Vector2.Zero, new Vector2(6, 0)) { LeaderLength = 3.75 };
            Near(3.75, ((DiametricDimension)diaDim.Clone()).LeaderLength, "Cloned DiametricDimension.LeaderLength");
            doc.Entities.Add(diaDim);

            var alignedDim = new AlignedDimension(Vector2.Zero, new Vector2(10, 0), 2.0) { ObliqueAngle = 15.0 };
            Near(15.0, ((AlignedDimension)alignedDim.Clone()).ObliqueAngle, "Cloned AlignedDimension.ObliqueAngle");
            doc.Entities.Add(alignedDim);

            var linearDim = new LinearDimension(Vector2.Zero, new Vector2(10, 0), 2.0, 0.0) { ObliqueAngle = 22.5 };
            Near(22.5, ((LinearDimension)linearDim.Clone()).ObliqueAngle, "Cloned LinearDimension.ObliqueAngle");
            doc.Entities.Add(linearDim);

            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "Round-3 entity optional tags save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Round-3 entity optional tags reload failed");

            Check(loaded.DrawingVariables.TryGetCustomVariable("$DIMASSOC", out var dimAssoc), "$DIMASSOC custom header round-tripped");
            Equal((short)2, (short)dimAssoc.Value, "$DIMASSOC value preserved");
            Near(1.75, loaded.Entities.Texts.Single().Thickness, "Text.Thickness round-tripped");
            Equal(true, loaded.Entities.Images.Single().ClipModeInverted, "Image.ClipModeInverted round-tripped");
            Equal(true, loaded.Entities.Wipeouts.Single().ClipModeInverted, "Wipeout.ClipModeInverted round-tripped");

            var actualLeader = loaded.Entities.Leaders.Single();
            Equal((short)1, actualLeader.HooklineDirection, "Leader.HooklineDirection round-tripped");
            Near(3.5, actualLeader.AnnotationHeight!.Value, "Leader.AnnotationHeight round-tripped");
            Near(12.0, actualLeader.AnnotationWidth!.Value, "Leader.AnnotationWidth round-tripped");
            Equal((Vector3?)new Vector3(1.0, 2.0, 3.0), actualLeader.BlockOffset, "Leader.BlockOffset round-tripped");

            Near(2.25, loaded.Entities.Dimensions.OfType<RadialDimension>().Single().LeaderLength, "RadialDimension.LeaderLength round-tripped");
            Near(3.75, loaded.Entities.Dimensions.OfType<DiametricDimension>().Single().LeaderLength, "DiametricDimension.LeaderLength round-tripped");
            Near(15.0, loaded.Entities.Dimensions.OfType<AlignedDimension>().Single().ObliqueAngle, "AlignedDimension.ObliqueAngle round-tripped");
            Near(22.5, loaded.Entities.Dimensions.OfType<LinearDimension>().Single().ObliqueAngle, "LinearDimension.ObliqueAngle round-tripped");
        }
    }

    private static void AuditConsistencyFixes()
    {
        // 1. DxfEntityCommonData normalizes "0" -> null for 347 and 390.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "950"), new(100, "AcDbEntity"), new(8, "0"),
            new(347, "0"), new(390, "0"),
            new(100, "AcDbLine"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var loaded = DxfDocument.Load(input) ?? throw new InvalidOperationException("Entity 347/390 zero-handle load failed");
        var line = loaded.Entities.Lines.Single();
        Check(line.MaterialHandle == null, "Entity group 347 '0' normalized to null");
        Check(line.PlotStyleNameHandle == null, "Entity group 390 '0' normalized to null");

        // 2. ImageDefinition rejects invalid path char at index > 0 in both constructor and File setter.
        Throws<ArgumentException>(() => new ImageDefinition("BAD", "dir/file\0.png", 10, 96, 10, 96, netDxf.Units.ImageResolutionUnits.Inches));
        var validDef = new ImageDefinition("GOOD", "dir/file.png", 10, 96, 10, 96, netDxf.Units.ImageResolutionUnits.Inches);
        Throws<ArgumentException>(() => validDef.File = "dir/bad\0.png");

        // 3. AnalyzeVersionCompatibility DataOmission diagnostics for Entity.MaterialHandle, Layer.ColorName, Layer.MaterialHandle.
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        var layer = new Layer("COMPAT_LAYER") { ColorName = "RAL$3000", MaterialHandle = "AA" };
        doc.Layers.Add(layer);
        doc.Entities.Add(new Line(Vector3.Zero, Vector3.UnitX) { Layer = layer, MaterialHandle = "BB" });

        var r2000 = doc.AnalyzeVersionCompatibility(DxfVersion.AutoCad2000);
        Check(!r2000.HasKnownRejections, "MaterialHandle/Layer.ColorName omissions should not be rejections");
        Check(r2000.HasKnownLosses, "R2000 report has DataOmission losses");
        Equal(1, r2000.Diagnostics.Count(d => d.Code == "LAYER_COLOR_NAME_OMITTED" && d.Kind == DxfVersionCompatibilityKind.DataOmission), "R2000 LAYER_COLOR_NAME_OMITTED");
        Equal(1, r2000.Diagnostics.Count(d => d.Code == "LAYER_MATERIAL_HANDLE_OMITTED" && d.Kind == DxfVersionCompatibilityKind.DataOmission), "R2000 LAYER_MATERIAL_HANDLE_OMITTED");
        Equal(1, r2000.Diagnostics.Count(d => d.Code == "ENTITY_MATERIAL_HANDLE_OMITTED" && d.Kind == DxfVersionCompatibilityKind.DataOmission), "R2000 ENTITY_MATERIAL_HANDLE_OMITTED");

        var r2004 = doc.AnalyzeVersionCompatibility(DxfVersion.AutoCad2004);
        Equal(0, r2004.Diagnostics.Count(d => d.Code == "LAYER_COLOR_NAME_OMITTED"), "R2004 retains Layer.ColorName");
        Equal(1, r2004.Diagnostics.Count(d => d.Code == "LAYER_MATERIAL_HANDLE_OMITTED"), "R2004 omits Layer.MaterialHandle");
        Equal(1, r2004.Diagnostics.Count(d => d.Code == "ENTITY_MATERIAL_HANDLE_OMITTED"), "R2004 omits Entity.MaterialHandle");

        var r2007 = doc.AnalyzeVersionCompatibility(DxfVersion.AutoCad2007);
        Equal(0, r2007.Diagnostics.Count, "R2007 retains Layer.ColorName, Layer.MaterialHandle, and Entity.MaterialHandle");
    }
}
