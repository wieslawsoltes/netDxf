// Copyright (c) netDxf contributors. Licensed under the MIT License.
using System.Text;
using netDxf;
using netDxf.Blocks;
using netDxf.Entities;
using netDxf.Header;
using netDxf.IO;
using netDxf.Objects;
using netDxf.Tables;
using netDxf.Units;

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
        Run("audit-fixes/round4-reader-block-appreg-table-entry-guards", AuditRound4ReaderBlockAppRegTableEntryGuards);
        Run("audit-fixes/round4-dimstyle-g70-and-stored-tags", AuditRound4DimStyleG70AndStoredTags);
        Run("audit-fixes/round4-linetype-xdata-leader-spline-ray-header", AuditRound4LinetypeXDataLeaderSplineRayHeader);
        Run("audit-fixes/round4-text-attr-dim51-mline-polyline-widths", AuditRound4TextAttrDim51MLinePolylineWidths);
        Run("audit-fixes/round4-views-vports-viewport-r2007-and-private-subclasses", AuditRound4ViewsVPortsViewportR2007AndPrivateSubclasses);
        Run("audit-fixes/round4-writer-layerstate-wipeout-polyface-nan-handseed-r12", AuditRound4WriterLayerStateWipeoutPolyfaceNaNHandseedR12);
        Run("audit-fixes/round5-p0-spline-fit-only-and-malformed-guards", AuditRound5SplineFitOnlyAndMalformedGuards);
        Run("audit-fixes/round5-p0-objects-102-control-and-deferred-resolution", AuditRound5Objects102ControlAndDeferredResolution);
        Run("audit-fixes/round5-p0-postprocess-viewport-leader-dstyle-guards", AuditRound5PostProcessViewportLeaderDStyleGuards);
        Run("audit-fixes/round5-p0-aci-color-header-dimstyle-mline-ucs-dimdsep", AuditRound5AciColorHeaderDimStyleMLineUcsDimdsep);
        Run("audit-fixes/round5-p0-ascii-framing-non-entity-strings", AuditRound5AsciiFramingNonEntityStrings);
        Run("audit-fixes/round5-p1-p2-subclasses-units-layer-dimadec-vp281", AuditRound5SubclassesUnitsLayerDimadecVp281);
        Run("audit-fixes/round5-p1-p2-leader-mline-dwf-dim-model-edge-cases", AuditRound5LeaderMLineDwfDimModelEdgeCases);
        Run("audit-fixes/round6-linetype-upright-and-block-record-preview-icon", AuditRound6LinetypeUprightAndBlockRecordPreviewIcon);
        Run("audit-fixes/round6-layout-model-taborder-and-subclass-isolation", AuditRound6LayoutModelTabOrderAndSubclassIsolation);
        Run("audit-fixes/round6-mline-wire-consistency-and-transform-guards", AuditRound6MLineWireConsistencyAndTransformGuards);
        Run("audit-fixes/round6-dimension-elevation-and-unattached-block-nre-guards", AuditRound6DimensionElevationAndUnattachedBlockNreGuards);
        Run("audit-fixes/round6-reader-subclass-isolation-truecolor-and-resilience", AuditRound6ReaderSubclassIsolationTrueColorAndResilience);
        Run("audit-fixes/round7-review-fixes", AuditRound7ReviewFixes);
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
        Check(vpRec.Tags.Any(t => t.Code == 281 && (short)t.Value == 4), "R2000+ Viewport emits group 281 RenderMode");
        Check(!vpRec.Tags.Any(t => t.Code is 292 or 282 or 141 or 142 or 332 or 333 or 348 or 170), "R2007+/R2004+ Viewport tags omitted on R2000");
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

    private static void AuditRound4ReaderBlockAppRegTableEntryGuards()
    {
        // TableObjects.HasReferences/GetReferences with missing or null names must not throw KeyNotFoundException.
        var fresh = new DxfDocument(DxfVersion.AutoCad2018);
        Equal(false, fresh.Layers.HasReferences("NON_EXISTENT"), "Missing layer HasReferences(string)");
        Equal(0, fresh.Layers.GetReferences("NON_EXISTENT").Count, "Missing layer GetReferences(string)");
        Equal(false, fresh.Layers.HasReferences((string)null!), "Null layer HasReferences(string)");
        Equal(0, fresh.Layers.GetReferences((string)null!).Count, "Null layer GetReferences(string)");
        var detachedLayer = new Layer("DETACHED");
        Equal(false, fresh.Layers.HasReferences(detachedLayer), "Detached layer HasReferences(T)");
        Equal(0, fresh.Layers.GetReferences(detachedLayer).Count, "Detached layer GetReferences(T)");
        Equal(false, fresh.Layers.HasReferences((Layer)null!), "Null layer HasReferences(T)");
        Equal(0, fresh.Layers.GetReferences((Layer)null!).Count, "Null layer GetReferences(T)");

        // Duplicate BLOCK_RECORD names, table entry missing 100 (hitting Code==0), empty/invalid INSERT block names,
        // anonymous *U1 block, empty/invalid AppReg XData names, and missing block in ATTRIB.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "1"), new(100, "AcDbSymbolTable"), new(70, (short)3),
            // Entry without 100 subclass marker (malformed legacy-like entry) followed by valid entries + duplicate name.
            new(0, "BLOCK_RECORD"), new(5, "10"), new(2, "NO_SUBCLASS"),
            new(0, "BLOCK_RECORD"), new(5, "11"), new(330, "1"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"),
            new(2, "DUP_REC"),
            new(0, "BLOCK_RECORD"), new(5, "12"), new(330, "1"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"),
            new(2, "DUP_REC"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // INSERT with empty block name + ATTRIB + SEQEND must be skipped cleanly without crashing ReadAttribute.
            new(0, "INSERT"), new(5, "100"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockReference"),
            new(66, (short)1), new(2, ""), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "101"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "V"),
            new(100, "AcDbAttribute"), new(2, "T1"), new(70, (short)0),
            new(0, "SEQEND"), new(5, "102"), new(100, "AcDbEntity"), new(8, "0"),
            // INSERT with invalid non-anonymous block name (contains '<').
            new(0, "INSERT"), new(5, "103"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockReference"),
            new(2, "BAD<NAME>"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            // INSERT referencing an undefined anonymous *U1 block should succeed via GetBlock anonymous creation.
            new(0, "INSERT"), new(5, "104"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockReference"),
            new(2, "*U1"), new(10, 1.0), new(20, 2.0), new(30, 0.0),
            // LINE with invalid empty/bad AppReg XData name must fall back cleanly instead of throwing.
            new(0, "LINE"), new(5, "105"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 5.0), new(21, 0.0), new(31, 0.0),
            new(1001, "BAD<APP>"), new(1000, "ok"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        foreach (bool binary in new[] { false, true })
        {
            using var input = new MemoryStream(RawFixtureBytes(tags, binary));
            var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-4 reader guard fixture failed");
            Equal(1, doc.Entities.Inserts.Count(), "Only anonymous *U1 INSERT retained");
            Equal("*U1", doc.Entities.Inserts.Single().Block.Name, "Anonymous *U1 block created safely");
            Equal(1, doc.Entities.Lines.Count(), "LINE with invalid XData AppReg loaded cleanly");
        }
    }

    private static void AuditRound4DimStyleG70AndStoredTags()
    {
        // First group 70 (symbol table flags = 64) must not be mistaken for DIMTFILLCLR when group 69=2 has no second 70,
        // while a post-69 group 70 IS read as DIMTFILLCLR.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "DIMSTYLE"), new(5, "A"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "DIMSTYLE"), new(105, "27"), new(330, "A"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbDimStyleTableRecord"),
            new(2, "STYLE_NO_FILLCLR"), new(70, (short)64), new(69, (short)2),
            new(0, "DIMSTYLE"), new(105, "28"), new(330, "A"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbDimStyleTableRecord"),
            new(2, "STYLE_WITH_FILLCLR"), new(70, (short)64), new(69, (short)2), new(70, (short)1),
            new(50, 0.7853981633974483), new(90, 2), new(270, (short)4), new(287, (short)3),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        foreach (bool binary in new[] { false, true })
        {
            using var input = new MemoryStream(RawFixtureBytes(tags, binary));
            var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("DimStyle g70 fixture failed");
            var noFillClr = doc.DimensionStyles["STYLE_NO_FILLCLR"]!;
            Check(noFillClr.TextFillColor == null || noFillClr.TextFillColor.Index != 64, "Symbol table flag 64 was not read as DIMTFILLCLR");
            var withFillClr = doc.DimensionStyles["STYLE_WITH_FILLCLR"]!;
            Equal((short)1, withFillClr.TextFillColor!.Index, "Post-69 group 70 read as DIMTFILLCLR");
            Near(0.7853981633974483, withFillClr.JogAngle!.Value, "DimStyle 50 JogAngle read");
            Equal((int?)2, withFillClr.ArcLengthSymbol, "DimStyle 90 ArcLengthSymbol read");
            Equal((short?)4, withFillClr.StoredDimUnit, "DimStyle 270 StoredDimUnit read");
            Equal((short?)3, withFillClr.StoredDimFit, "DimStyle 287 StoredDimFit read");

            var cloned = (DimensionStyle)withFillClr.Clone("STYLE_CLONED");
            Near(0.7853981633974483, cloned.JogAngle!.Value, "Cloned JogAngle");
            Equal((int?)2, cloned.ArcLengthSymbol, "Cloned ArcLengthSymbol");
            Equal((short?)4, cloned.StoredDimUnit, "Cloned StoredDimUnit");
            Equal((short?)3, cloned.StoredDimFit, "Cloned StoredDimFit");

            using var output = new MemoryStream();
            Check(doc.Save(output, binary), "DimStyle round-trip save failed");
            output.Position = 0;
            var reloaded = DxfDocument.Load(output) ?? throw new InvalidOperationException("DimStyle round-trip reload failed");
            var rt = reloaded.DimensionStyles["STYLE_WITH_FILLCLR"]!;
            Equal((short)1, rt.TextFillColor!.Index, "Round-trip DIMTFILLCLR");
            Near(0.7853981633974483, rt.JogAngle!.Value, "Round-trip JogAngle");
            Equal((int?)2, rt.ArcLengthSymbol, "Round-trip ArcLengthSymbol");
            Equal((short?)4, rt.StoredDimUnit, "Round-trip StoredDimUnit");
            Equal((short?)3, rt.StoredDimFit, "Round-trip StoredDimFit");
        }

        // Verify R2000 gates R2007+ DIMSTYLE groups 50 and 90 while keeping 270 and 287.
        var doc2000 = new DxfDocument(DxfVersion.AutoCad2000);
        doc2000.DimensionStyles.Add(new DimensionStyle("R2000_DIM")
        {
            JogAngle = 0.5,
            ArcLengthSymbol = 1,
            StoredDimUnit = 2,
            StoredDimFit = 3
        });
        using var r2000Stream = new MemoryStream();
        Check(doc2000.Save(r2000Stream, false), "R2000 DimStyle save failed");
        r2000Stream.Position = 0;
        var raw2000 = DxfRawDocument.Load(r2000Stream);
        var dsRec = raw2000.Sections.Single(s => s.Name == "TABLES").Records.Single(r =>
            r.Name == "DIMSTYLE" && r.Tags.Any(t => t.Code == 2 && (string)t.Value == "R2000_DIM"));
        Check(!dsRec.Tags.Any(t => t.Code == 50 || t.Code == 90), "R2007+ DIMSTYLE groups 50 and 90 omitted on R2000");
        Check(dsRec.Tags.Any(t => t.Code == 270 && (short)t.Value == 2), "DIMSTYLE 270 emitted on R2000");
        Check(dsRec.Tags.Any(t => t.Code == 287 && (short)t.Value == 3), "DIMSTYLE 287 emitted on R2000");
    }

    private static void AuditRound4LinetypeXDataLeaderSplineRayHeader()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$acadver"), new(1, "AC1032"),
            new(9, "$textsize"), new(40, 4.5),
            new(9, "$SPLINESEGS"), new(70, short.MinValue),
            new(9, "$EMPTY_CUSTOM"),
            new(9, "$VALID_CUSTOM"), new(1, "Hello"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "STYLE"), new(5, "3"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "STYLE"), new(5, "30"), new(330, "3"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbTextStyleTableRecord"),
            new(2, "Standard"), new(70, (short)0), new(40, 0.0), new(41, 1.0), new(50, 0.0), new(71, (short)0), new(42, 2.5), new(3, "txt"),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "LTYPE"), new(5, "5"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LTYPE"), new(5, "50"), new(330, "5"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLinetypeTableRecord"),
            new(2, "COMPLEX_XDATA"), new(70, (short)0), new(3, "Text seg"), new(72, (short)65), new(73, (short)1), new(40, 2.0),
            // Complex text segment omitting group 46 (must default scale=1.0) followed by 1001 XData (must be preserved).
            new(49, 1.0), new(74, (short)2), new(340, "30"), new(9, "HW"),
            new(1001, "LT_APP"), new(1000, "preserved"),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "LAYER"), new(5, "2"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "LAYER"), new(5, "20"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "0"), new(70, (short)0), new(62, (short)7), new(6, "Continuous"),
            new(0, "LAYER"), new(5, "21"), new(330, "2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "MINVAL_LAYER"), new(70, (short)0), new(62, short.MinValue), new(6, "Continuous"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // LINE with unmapped XData code 1006 + invalid 1002 control string + oversized 1000 string + valid 1000 string.
            new(0, "LINE"), new(5, "200"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 2.0), new(21, 0.0), new(31, 0.0),
            new(1001, "XTEST"), new(1006, "unmapped"), new(1002, "BAD"), new(1000, new string('A', 260)), new(1000, "good"),
            // LEADER with non-contiguous group 10 tags and a vertex omitting group 20.
            new(0, "LEADER"), new(5, "201"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLeader"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(77, (short)1),
            new(10, 10.0), new(30, 0.0),
            // Planar SPLINE with flags=8 and omitted 210/220/230, plus degree=0 clamped to 1.
            new(0, "SPLINE"), new(5, "202"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbSpline"),
            new(70, (short)8), new(71, (short)0),
            new(40, 0.0), new(40, 0.0), new(40, 1.0), new(40, 1.0),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(10, 5.0), new(20, 5.0), new(30, 0.0),
            // Empty SPLINE (0 ctrl, 0 fit) must return null cleanly.
            new(0, "SPLINE"), new(5, "203"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbSpline"),
            new(70, (short)0), new(71, (short)3),
            // Zero-direction RAY and XLINE must be skipped cleanly instead of throwing.
            new(0, "RAY"), new(5, "204"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRay"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 0.0), new(21, 0.0), new(31, 0.0),
            new(0, "XLINE"), new(5, "205"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbXline"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 0.0), new(21, 0.0), new(31, 0.0),
            // Malformed TOLERANCE string & stray XData tag without 1001 must not trigger Debug.Assert.
            new(0, "TOLERANCE"), new(5, "206"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbFcf"),
            new(1, "{unterminated%%v1%%v2%%v3%%v4%%v5%%v6%%v7"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(1000, "stray_without_1001"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        foreach (bool binary in new[] { false, true })
        {
            using var input = new MemoryStream(RawFixtureBytes(tags, binary));
            var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-4 linetype/xdata/leader/spline/ray/header fixture failed");

            Near(4.5, doc.DrawingVariables.TextSize, "Lowercase $textsize parsed");
            Equal(short.MaxValue, doc.DrawingVariables.SplineSegs, "$SPLINESEGS short.MinValue guarded");
            Check(!doc.DrawingVariables.ContainsCustomVariable("$EMPTY_CUSTOM"), "Empty custom header skipped");
            Check(doc.DrawingVariables.TryGetCustomVariable("$VALID_CUSTOM", out var validCustom), "Custom header after empty preserved");
            Equal("Hello", (string)validCustom.Value, "Valid custom header value");

            var minLayer = doc.Layers["MINVAL_LAYER"]!;
            Equal(false, minLayer.IsVisible, "short.MinValue layer 62 marks layer off");
            Equal((short)7, minLayer.Color.Index, "short.MinValue layer 62 color guarded");

            var lt = doc.Linetypes["COMPLEX_XDATA"]!;
            Equal(1, lt.Segments.Count, "Complex linetype segment count");
            Near(1.0, ((LinetypeTextSegment)lt.Segments[0]).Scale, "Complex linetype omitted group 46 defaults to 1.0");
            Check(lt.XData.ContainsAppId("LT_APP"), "Complex linetype XData preserved after segment");

            var line = doc.Entities.Lines.Single();
            var xRecords = line.XData["XTEST"].XDataRecord;
            Equal(1, xRecords.Count, "Only valid XData record kept; unmapped and malformed skipped");
            Equal("good", (string)xRecords[0].Value, "Valid XData string preserved");

            var leader = doc.Entities.Leaders.Single();
            Equal(2, leader.Vertexes.Count, "Non-contiguous leader vertices accumulated");
            Near(10.0, leader.Vertexes[1].X, "Second leader vertex X");
            Near(0.0, leader.Vertexes[1].Y, "Second leader vertex omitted Y defaulted to 0");

            var spline = doc.Entities.Splines.Single();
            Equal((short)1, spline.Degree, "Spline degree < 1 clamped to 1");
            var planarProp = typeof(Spline).GetProperty("HasPlanarNormal", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            Equal(true, (bool)planarProp.GetValue(spline)!, "Planar spline HasPlanarNormal set");
            var splineClone = (Spline)spline.Clone();
            Equal(true, (bool)planarProp.GetValue(splineClone)!, "Spline copy constructor preserves HasPlanarNormal");

            Equal(0, doc.Entities.Rays.Count(), "Zero-direction RAY skipped");
            Equal(0, doc.Entities.XLines.Count(), "Zero-direction XLINE skipped");
        }

        // Also verify malformed XData records (1002 invalid control string + >255-char 1000 string) in raw ASCII are skipped cleanly
        // while non-hex group 1005 continues to be rejected strictly by TextCodeValueReader.
        string badXDataAscii = string.Join("\n",
            "0", "SECTION", "2", "HEADER", "9", "$ACADVER", "1", "AC1032", "0", "ENDSEC",
            "0", "SECTION", "2", "ENTITIES",
            "0", "LINE", "5", "210", "100", "AcDbEntity", "8", "0", "100", "AcDbLine",
            "10", "0.0", "20", "0.0", "30", "0.0", "11", "1.0", "21", "0.0", "31", "0.0",
            "1001", "XHEX", "1002", "NOT_BRACE", "1000", new string('Z', 260), "1000", "ok_hex",
            "0", "ENDSEC", "0", "EOF", "");
        using var hexIn = new MemoryStream(Encoding.UTF8.GetBytes(badXDataAscii));
        var hexDoc = DxfDocument.Load(hexIn) ?? throw new InvalidOperationException("Malformed XData ASCII load failed");
        var hexRecs = hexDoc.Entities.Lines.Single().XData["XHEX"].XDataRecord;
        Equal(1, hexRecs.Count, "Malformed XData records skipped cleanly in ASCII");
        Equal("ok_hex", (string)hexRecs[0].Value, "Valid XData record after malformed records preserved");
    }

    private static void AuditRound4TextAttrDim51MLinePolylineWidths()
    {
        // 1. Omitted 11/21/31 on non-BaselineLeft TEXT/ATTDEF/ATTRIB + TEXT obliqueAngle 345 -> -15 + ATTDEF/ATTRIB thickness 39.
        // 2. Dimension group 51 HorizontalDirection + group 70 bitmasking with extra bit 8.
        // 3. MLine group 340 handle fallback when group 2 omitted + 75/42 area fill parameters.
        // 4. Heavyweight AcDb2dPolyline default 40/41 widths applied when VERTEX omits 40/41.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(9, "$HANDSEED"), new(5, "1000"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "40"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"),
            new(2, "R4_BLK"), new(70, (short)2), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTDEF"), new(5, "41"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(39, 1.25), new(10, 7.0), new(20, 8.0), new(30, 0.0), new(40, 2.5), new(1, "DEF"), new(72, (short)1),
            new(100, "AcDbAttributeDefinition"), new(3, "P"), new(2, "TAG_R4"), new(70, (short)0), new(74, (short)2),
            new(0, "ENDBLK"), new(5, "42"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "TEXT"), new(5, "50"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 12.0), new(20, 14.0), new(30, 0.0), new(40, 2.5), new(1, "Centered"),
            new(51, 345.0), new(72, (short)1), new(73, (short)2),
            new(0, "INSERT"), new(5, "51"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(66, (short)1), new(2, "R4_BLK"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "52"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(39, 2.5), new(10, 3.0), new(20, 4.0), new(30, 0.0), new(40, 2.5), new(1, "VAL"), new(72, (short)2),
            new(100, "AcDbAttribute"), new(2, "TAG_R4"), new(70, (short)0), new(74, (short)1),
            new(0, "SEQEND"), new(5, "53"), new(100, "AcDbEntity"), new(8, "0"),
            // Linear DIMENSION with group 70 having extra bit 8 set (0 | 8 | 32 = 40) and group 51 = 25.0.
            new(0, "DIMENSION"), new(5, "54"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(10, 10.0), new(20, 5.0), new(30, 0.0), new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(70, (short)40), new(51, 25.0),
            new(100, "AcDbAlignedDimension"), new(13, 0.0), new(23, 0.0), new(33, 0.0), new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(100, "AcDbRotatedDimension"),
            // MLINE omitting group 2 but referencing MLINESTYLE via group 340="900", with 75/42 area fill params.
            new(0, "MLINE"), new(5, "55"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbMline"),
            new(340, "900"), new(40, 1.0), new(70, (short)0), new(71, (short)1), new(72, (short)2), new(73, (short)1),
            new(11, 0.0), new(21, 0.0), new(31, 0.0), new(12, 1.0), new(22, 0.0), new(32, 0.0), new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)2), new(41, 0.0), new(41, 0.0), new(75, (short)2), new(42, 0.25), new(42, 0.75),
            new(11, 10.0), new(21, 0.0), new(31, 0.0), new(12, 1.0), new(22, 0.0), new(32, 0.0), new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)2), new(41, 0.0), new(41, 0.0), new(75, (short)0),
            // Heavyweight fitted AcDb2dPolyline with header 40=0.5, 41=0.75 and vertex omitting 40/41.
            new(0, "POLYLINE"), new(5, "56"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDb2dPolyline"), new(66, (short)1), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(40, 0.5), new(41, 0.75), new(70, (short)4), new(75, (short)5),
            new(0, "VERTEX"), new(5, "57"), new(330, "56"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbVertex"), new(100, "AcDb2dVertex"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(70, (short)16),
            new(0, "VERTEX"), new(5, "58"), new(330, "56"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbVertex"), new(100, "AcDb2dVertex"),
            new(10, 10.0), new(20, 5.0), new(30, 0.0), new(40, 1.2), new(70, (short)16),
            new(0, "SEQEND"), new(5, "59"), new(330, "56"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "C"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_MLINESTYLE"), new(350, "D"),
            new(0, "DICTIONARY"), new(5, "D"), new(330, "C"), new(100, "AcDbDictionary"),
            new(3, "BY_HANDLE_MLS"), new(350, "900"),
            new(0, "MLINESTYLE"), new(5, "900"), new(330, "D"), new(100, "AcDbMlineStyle"),
            new(2, "BY_HANDLE_MLS"), new(70, (short)0), new(3, ""), new(62, (short)256), new(51, 90.0), new(52, 90.0),
            new(71, (short)1), new(49, 0.0), new(62, (short)256), new(6, "BYLAYER"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        foreach (bool binary in new[] { false, true })
        {
            using var input = new MemoryStream(RawFixtureBytes(tags, binary));
            var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-4 text/attr/dim/mline/poly fixture failed");

            var text = doc.Entities.Texts.Single();
            Equal(new Vector3(12.0, 14.0, 0.0), text.Position, "TEXT omitted 11/21/31 fell back to firstAlignmentPoint");
            Near(-15.0, text.ObliqueAngle, "TEXT obliqueAngle 345 normalized to -15");

            var attDef = doc.Blocks["R4_BLK"].AttributeDefinitions["TAG_R4"];
            Equal(new Vector3(7.0, 8.0, 0.0), attDef.Position, "ATTDEF omitted 11/21/31 fell back to firstAlignmentPoint");
            Near(1.25, attDef.Thickness, "ATTDEF 39 Thickness read");
            Near(1.25, ((AttributeDefinition)attDef.Clone()).Thickness, "ATTDEF Clone preserves Thickness");

            var attrib = doc.Entities.Inserts.Single().Attributes.Single();
            Equal(new Vector3(3.0, 4.0, 0.0), attrib.Position, "ATTRIB omitted 11/21/31 fell back to firstAlignmentPoint");
            Near(2.5, attrib.Thickness, "ATTRIB 39 Thickness read");
            Near(2.5, ((netDxf.Entities.Attribute)attrib.Clone()).Thickness, "ATTRIB Clone preserves Thickness");

            var dim = doc.Entities.Dimensions.Single();
            Check(dim is LinearDimension, "Dimension group 70 masked with & 0x07 selected LinearDimension");
            Near(25.0, dim.HorizontalDirection, "Dimension 51 HorizontalDirection read");
            Near(25.0, ((LinearDimension)dim.Clone()).HorizontalDirection, "Dimension Clone preserves HorizontalDirection");

            var mline = doc.Entities.MLines.Single();
            Equal("BY_HANDLE_MLS", mline.Style.Name, "MLine resolved style via group 340 handle fallback");
            Equal(2, mline.Vertexes[0].AreaFillParameters[0].Count, "MLine 75/42 area fill parameters read");
            Near(0.25, mline.Vertexes[0].AreaFillParameters[0][0], "MLine fill param 0");
            Near(0.75, mline.Vertexes[0].AreaFillParameters[0][1], "MLine fill param 1");
            Equal(2, ((MLine)mline.Clone()).Vertexes[0].AreaFillParameters[0].Count, "MLine Clone preserves AreaFillParameters");

            var poly = doc.Entities.Polylines2D.Single();
            Near(0.5, poly.Vertexes[0].StartWidth, "Heavyweight 2D polyline vertex inherited header 40 StartWidth");
            Near(0.75, poly.Vertexes[0].EndWidth, "Heavyweight 2D polyline vertex inherited header 41 EndWidth");
            Near(1.2, poly.Vertexes[1].StartWidth, "Heavyweight 2D polyline vertex explicit 40 overrides header");
            Near(0.75, poly.Vertexes[1].EndWidth, "Heavyweight 2D polyline vertex omitted 41 inherited header");

            // Round-trip save/reload of ATTRIB/ATTDEF Thickness, Dimension 51, and MLine 75/42.
            using var rtStream = new MemoryStream();
            Check(doc.Save(rtStream, binary), "Round-4 entity round-trip save failed");
            rtStream.Position = 0;
            var reloaded = DxfDocument.Load(rtStream) ?? throw new InvalidOperationException("Round-4 entity round-trip reload failed");
            Near(1.25, reloaded.Blocks["R4_BLK"].AttributeDefinitions["TAG_R4"].Thickness, "Round-trip ATTDEF Thickness");
            Near(2.5, reloaded.Entities.Inserts.Single().Attributes.Single().Thickness, "Round-trip ATTRIB Thickness");
            Near(25.0, reloaded.Entities.Dimensions.Single().HorizontalDirection, "Round-trip Dimension 51");
            Near(0.75, reloaded.Entities.MLines.Single().Vertexes[0].AreaFillParameters[0][1], "Round-trip MLine 75/42");
        }

        // PaperSpace Insert ATTRIB emits group 67 = 1.
        var psDoc = new DxfDocument(DxfVersion.AutoCad2018);
        var psBlock = new Block("PS_ATT_BLK");
        psBlock.AttributeDefinitions.Add(new AttributeDefinition("PS_TAG") { Value = "V1", Thickness = 0.5 });
        psDoc.Layouts.Add(new Layout("PS_Sheet"));
        psDoc.Entities.ActiveLayout = "PS_Sheet";
        psDoc.Entities.Add(new Insert(psBlock));
        using var psStream = new MemoryStream();
        Check(psDoc.Save(psStream, false), "PaperSpace Insert save failed");
        psStream.Position = 0;
        var psRaw = DxfRawDocument.Load(psStream);
        var attribRec = psRaw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "ATTRIB");
        Check(attribRec.Tags.Any(t => t.Code == 67 && (short)t.Value == 1), "PaperSpace ATTRIB emits group 67 = 1");

        // ArcLengthDimension.TransformBy uses 3x3 determinant (reflection across x=y has M11*M22*M33=0 but det=-1).
        var arcDim = new ArcLengthDimension(Vector2.Zero, 10.0, 0.0, 60.0, 12.0);
        var swapXyReflection = new Matrix3(0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0);
        arcDim.TransformBy(swapXyReflection, Vector3.Zero);
        Near(30.0, arcDim.StartAngle, "ArcLengthDimension determinant reflection swapped StartAngle");
        Near(90.0, arcDim.EndAngle, "ArcLengthDimension determinant reflection swapped EndAngle");
    }

    private static void AuditRound4ViewsVPortsViewportR2007AndPrivateSubclasses()
    {
        // Private subclass repeating public codes on VIEW, VPORT, VIEWPORT + duplicate 340 on VIEWPORT.
        var privateTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "VPORT"), new(5, "8"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "VPORT"), new(5, "30"), new(330, "8"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbViewportTableRecord"),
            new(2, "*Active"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(11, 1.0), new(21, 1.0),
            new(12, 0.0), new(22, 0.0), new(40, 100.0), new(41, 1.5),
            new(100, "AcDbPrivateVPortData"), new(10, 999.0), new(40, 999.0), new(70, (short)99),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "VIEW"), new(5, "6"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "VIEW"), new(5, "31"), new(330, "6"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbViewTableRecord"),
            new(2, "PRIV_VIEW"), new(70, (short)0), new(40, 50.0), new(10, 1.0), new(20, 2.0), new(41, 60.0),
            new(11, 0.0), new(21, 0.0), new(31, 1.0), new(12, 0.0), new(22, 0.0), new(32, 0.0),
            new(100, "AcDbPrivateViewData"), new(40, 999.0), new(72, (short)1), new(332, "BAD"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "VIEWPORT"), new(5, "200"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbViewport"),
            new(10, 5.0), new(20, 6.0), new(30, 0.0), new(40, 20.0), new(41, 10.0), new(68, (short)2), new(69, (short)2),
            new(340, "AAA"), new(340, "BBB"),
            new(100, "AcDbPrivateViewportData"), new(40, 999.0), new(340, "CCC"), new(61, (short)99),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var privIn = new MemoryStream(RawFixtureBytes(privateTags, false));
        var privDoc = DxfDocument.Load(privIn) ?? throw new InvalidOperationException("Private subclass VIEW/VPORT/VIEWPORT load failed");
        Near(100.0, privDoc.VPorts["*Active"].ViewHeight, "VPORT private subclass did not overwrite ViewHeight or throw duplicate");
        Near(50.0, privDoc.Views["PRIV_VIEW"].Height, "VIEW private subclass did not overwrite Height");
        Equal(null, privDoc.Views["PRIV_VIEW"].BackgroundHandle, "VIEW private subclass 332 ignored");
        Near(20.0, privDoc.Entities.Viewports.Single().Width, "VIEWPORT private subclass did not overwrite Width");
        Equal((short?)null, privDoc.Entities.Viewports.Single().MajorGridLines, "VIEWPORT private subclass 61 ignored");

        // R2007+ properties on View, VPort, Viewport: Clone + ASCII/Binary round-trip + R2000 gating.
        var ambient = new AciColor(12, 34, 56);
        var view = new View("R2007_VIEW")
        {
            BackgroundHandle = "A1",
            VisualStyleHandle = "A2",
            DefaultLightingOn = true,
            DefaultLightingType = 1,
            Brightness = 15.0,
            Contrast = 20.0,
            AmbientLightColor = (AciColor)ambient.Clone(),
            AmbientLightColorName = "Book$AmbV"
        };
        var viewClone = (View)view.Clone("R2007_VIEW_CLONE");
        Equal("A1", viewClone.BackgroundHandle, "Cloned View.BackgroundHandle");
        Equal("A2", viewClone.VisualStyleHandle, "Cloned View.VisualStyleHandle");
        Equal((bool?)true, viewClone.DefaultLightingOn, "Cloned View.DefaultLightingOn");
        Equal((short?)1, viewClone.DefaultLightingType, "Cloned View.DefaultLightingType");
        Near(15.0, viewClone.Brightness!.Value, "Cloned View.Brightness");
        Near(20.0, viewClone.Contrast!.Value, "Cloned View.Contrast");
        Equal(ambient, viewClone.AmbientLightColor, "Cloned View.AmbientLightColor");
        Equal("Book$AmbV", viewClone.AmbientLightColorName, "Cloned View.AmbientLightColorName");

        var vport = new VPort("R2007_VP")
        {
            GridBehavior = 7,
            MajorGridLines = 5,
            BackgroundHandle = "B1",
            ShadePlotHandle = "B2",
            VisualStyleHandle = "B3",
            DefaultLightingOn = false,
            DefaultLightingType = 0,
            Brightness = 5.5,
            Contrast = 10.5,
            AmbientLightColor = (AciColor)ambient.Clone(),
            AmbientLightColorName = "Book$AmbVP"
        };
        var vportClone = (VPort)vport.Clone("R2007_VP_CLONE");
        Equal((short?)7, vportClone.GridBehavior, "Cloned VPort.GridBehavior");
        Equal((short?)5, vportClone.MajorGridLines, "Cloned VPort.MajorGridLines");
        Equal("B2", vportClone.ShadePlotHandle, "Cloned VPort.ShadePlotHandle");
        Equal(ambient, vportClone.AmbientLightColor, "Cloned VPort.AmbientLightColor");

        var viewport = new Viewport(new Vector2(0, 0), new Vector2(50, 40))
        {
            MajorGridLines = 8,
            AmbientLightColor = (AciColor)ambient.Clone(),
            AmbientLightColorName = "Book$AmbEnt"
        };
        var vpClone = (Viewport)viewport.Clone();
        Equal((short?)8, vpClone.MajorGridLines, "Cloned Viewport.MajorGridLines");
        Equal(ambient, vpClone.AmbientLightColor, "Cloned Viewport.AmbientLightColor");
        Equal("Book$AmbEnt", vpClone.AmbientLightColorName, "Cloned Viewport.AmbientLightColorName");

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Views.Add((View)view.Clone());
            doc.VPorts.Add((VPort)vport.Clone());
            doc.Entities.Add((Viewport)viewport.Clone());
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "R2007 View/VPort/Viewport save failed");
            stream.Position = 0;
            var loaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("R2007 View/VPort/Viewport reload failed");

            var lv = loaded.Views["R2007_VIEW"]!;
            Equal("A1", lv.BackgroundHandle, "RT View.BackgroundHandle");
            Equal("A2", lv.VisualStyleHandle, "RT View.VisualStyleHandle");
            Equal((bool?)true, lv.DefaultLightingOn, "RT View.DefaultLightingOn");
            Equal((short?)1, lv.DefaultLightingType, "RT View.DefaultLightingType");
            Near(15.0, lv.Brightness!.Value, "RT View.Brightness");
            Near(20.0, lv.Contrast!.Value, "RT View.Contrast");
            Equal(ambient, lv.AmbientLightColor, "RT View.AmbientLightColor");
            Equal("Book$AmbV", lv.AmbientLightColorName, "RT View.AmbientLightColorName");

            var lvp = loaded.VPorts["R2007_VP"]!;
            Equal((short?)7, lvp.GridBehavior, "RT VPort.GridBehavior");
            Equal((short?)5, lvp.MajorGridLines, "RT VPort.MajorGridLines");
            Equal("B1", lvp.BackgroundHandle, "RT VPort.BackgroundHandle");
            Equal("B2", lvp.ShadePlotHandle, "RT VPort.ShadePlotHandle");
            Equal("B3", lvp.VisualStyleHandle, "RT VPort.VisualStyleHandle");
            Equal((bool?)false, lvp.DefaultLightingOn, "RT VPort.DefaultLightingOn");
            Equal((short?)0, lvp.DefaultLightingType, "RT VPort.DefaultLightingType");
            Near(5.5, lvp.Brightness!.Value, "RT VPort.Brightness");
            Near(10.5, lvp.Contrast!.Value, "RT VPort.Contrast");
            Equal(ambient, lvp.AmbientLightColor, "RT VPort.AmbientLightColor");
            Equal("Book$AmbVP", lvp.AmbientLightColorName, "RT VPort.AmbientLightColorName");

            var lent = loaded.Entities.Viewports.Single();
            Equal((short?)8, lent.MajorGridLines, "RT Viewport.MajorGridLines");
            Equal(ambient, lent.AmbientLightColor, "RT Viewport.AmbientLightColor");
            Equal("Book$AmbEnt", lent.AmbientLightColorName, "RT Viewport.AmbientLightColorName");
        }

        // R2000 omits R2007+ properties on View, VPort, and Viewport.
        var doc2000 = new DxfDocument(DxfVersion.AutoCad2000);
        doc2000.Views.Add((View)view.Clone());
        doc2000.VPorts.Add((VPort)vport.Clone());
        doc2000.Entities.Add((Viewport)viewport.Clone());
        using var r2000Out = new MemoryStream();
        Check(doc2000.Save(r2000Out, false), "R2000 View/VPort/Viewport save failed");
        r2000Out.Position = 0;
        var raw2000 = DxfRawDocument.Load(r2000Out);
        var viewRec2000 = raw2000.Sections.Single(s => s.Name == "TABLES").Records.Single(r =>
            r.Name == "VIEW" && r.Tags.Any(t => t.Code == 2 && (string)t.Value == "R2007_VIEW"));
        Check(!viewRec2000.Tags.Any(t => t.Code is 332 or 348 or 292 or 282 or 141 or 142 or 63 or 421 or 431), "R2007+ VIEW tags omitted on R2000");
        var vportRec2000 = raw2000.Sections.Single(s => s.Name == "TABLES").Records.Single(r =>
            r.Name == "VPORT" && r.Tags.Any(t => t.Code == 2 && (string)t.Value == "R2007_VP"));
        Check(!vportRec2000.Tags.Any(t => t.Code is 60 or 61 or 332 or 333 or 348 or 292 or 282 or 141 or 142 or 63 or 421 or 431), "R2007+ VPORT tags omitted on R2000");
        var vpRec2000 = raw2000.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r =>
            r.Name == "VIEWPORT" && r.Tags.Any(t => t.Code == 69 && (short)t.Value == 2));
        Check(!vpRec2000.Tags.Any(t => t.Code is 61 or 63 or 421 or 431), "R2007+ VIEWPORT tags omitted on R2000");
    }

    private static void AuditRound4WriterLayerStateWipeoutPolyfaceNaNHandseedR12()
    {
        // 1. WriteLayerStateProperties with layer/linetype absent from document tables falls back to 8/6.
        // 2. PreProcessPolyline2D / PreProcessPolyline3D with <2 vertices & smoothing save cleanly.
        // 3. WritePolyline polyface face VERTEX always emits required group 8.
        // 4. WriteWipeout emits (90, 0) and (70, (short)7).
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        var layerState = new LayerState("ABSENT_STATE");
        doc.Layers.StateManager.Add(layerState);
        // Add a LayerStateProperties whose Name ("MISSING_LAYER") is genuinely absent from doc.Layers
        // (keyed under existing layer "0" so Properties_BeforeAddItem accepts it), then assign an absent
        // linetype so WriteLayerStateProperties exercises BOTH group 8 and group 6 fallback paths.
        var missingLayerProps = new LayerStateProperties("MISSING_LAYER");
        layerState.Properties.Add("0", missingLayerProps);
        missingLayerProps.LinetypeName = "MISSING_LTYPE";
        Check(!doc.Layers.Contains("MISSING_LAYER"), "MISSING_LAYER must be absent from doc.Layers");
        Check(layerState.Properties.Values.Any(p => p.Name == "MISSING_LAYER"), "MISSING_LAYER entry must be present in LayerState");

        doc.Entities.Add(new Polyline2D(new[] { new Polyline2DVertex(0, 0) }) { SmoothType = PolylineSmoothType.Quadratic });
        doc.Entities.Add(new Polyline3D(new[] { Vector3.Zero }) { SmoothType = PolylineSmoothType.Cubic });
        doc.Entities.Add(new Wipeout(0, 0, 10, 10));
        var meshLayer = new Layer("MESH_LAYER");
        var faceLayer = new Layer("FACE_LAYER");
        doc.Layers.Add(meshLayer);
        doc.Layers.Add(faceLayer);
        var polyface = new PolyfaceMesh(
            new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
            new[]
            {
                new PolyfaceMeshFace(new short[] { 1, 2, 3 }),
                new PolyfaceMeshFace(new short[] { 1, 2, 3 }) { Layer = faceLayer }
            })
        { Layer = meshLayer };
        doc.Entities.Add(polyface);

        foreach (bool binary in new[] { false, true })
        {
            using var stream = new MemoryStream();
            Check(doc.Save(stream, binary), "Round-4 writer save failed");
            stream.Position = 0;
            var raw = DxfRawDocument.Load(stream);

            var wipeoutRec = raw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "WIPEOUT");
            Check(wipeoutRec.Tags.Any(t => t.Code == 90 && (int)t.Value == 0), "WIPEOUT emits (90, 0)");
            Check(wipeoutRec.Tags.Any(t => t.Code == 70 && (short)t.Value == 7), "WIPEOUT emits (70, 7)");

            var faceVertexRecs = raw.Sections.Single(s => s.Name == "ENTITIES").Records.Where(r =>
                r.Name == "VERTEX" && r.Tags.Any(t => t.Code == 100 && (string)t.Value == "AcDbFaceRecord")).ToList();
            Check(faceVertexRecs.Count == 2, "Expected two polyface face VERTEX records");
            Check(!faceVertexRecs[0].Tags.Any(t => t.Code == 8), "Default polyface face VERTEX omits redundant group 8");
            Check(faceVertexRecs[1].Tags.Any(t => t.Code == 8 && (string)t.Value == "FACE_LAYER"), "Explicit face layer emits group 8");

            var stateXRecord = raw.Sections.Single(s => s.Name == "OBJECTS").Records.Single(r =>
                r.Name == "XRECORD" && r.Tags.Any(t => t.Code == 6 && (string)t.Value == "MISSING_LTYPE"));
            Check(stateXRecord.Tags.Any(t => t.Code == 8 && (string)t.Value == "MISSING_LAYER"), "LayerState properties emitted group 8 fallback for absent layer");

            stream.Position = 0;
            var reloaded = DxfDocument.Load(stream) ?? throw new InvalidOperationException("Round-4 writer reload failed");
            Check(reloaded.Layers.StateManager.Contains("ABSENT_STATE"), "LayerState with fallback 8/6 reloaded without throwing");
        }

        // 5. DxfWriter (ASCII & Binary) rejects NaN and Infinity floating-point coordinates via WriteDouble.
        foreach (bool binary in new[] { false, true })
        {
            foreach (double bad in new[] { double.NaN, double.PositiveInfinity, double.NegativeInfinity })
            {
                var badDoc = new DxfDocument(DxfVersion.AutoCad2018);
                badDoc.Entities.Add(new Line(new Vector3(bad, 0.0, 0.0), Vector3.UnitX));
                using var ms = new MemoryStream();
#if DEBUG
                Throws<ArgumentOutOfRangeException>(() => badDoc.Save(ms, binary));
#else
                Check(!badDoc.Save(ms, binary), "DxfDocument.Save accepted non-finite double value.");
#endif
            }
        }

        // 6. $HANDSEED exceeds max numeric handle in AddedObjects when saving after loading low $HANDSEED.
        var lowSeedTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(9, "$HANDSEED"), new(5, "10"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "FFFF"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using var lowSeedIn = new MemoryStream(RawFixtureBytes(lowSeedTags, false));
        var lowSeedDoc = DxfDocument.Load(lowSeedIn) ?? throw new InvalidOperationException("Low $HANDSEED load failed");
        using var lowSeedOut = new MemoryStream();
        Check(lowSeedDoc.Save(lowSeedOut, false), "Low $HANDSEED save failed");
        ulong savedSeed = ulong.Parse(lowSeedDoc.DrawingVariables.HandleSeed, System.Globalization.NumberStyles.HexNumber, System.Globalization.CultureInfo.InvariantCulture);
        Check(savedSeed > 0xFFFFUL, "$HANDSEED must exceed max existing object handle 0xFFFF");

        // 7. DxfR12Codec rejects MaterialHandle, PlotStyleName*, Layer.ColorName, and nonzero Text/ATTDEF/ATTRIB Thickness.
        var badLayerColor = new Layer("L1") { ColorName = "RAL$1000" };
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { Layer = badLayerColor } }));
        var badLayerMat = new Layer("L2") { MaterialHandle = "AA" };
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { Layer = badLayerMat } }));
        var badLayerPlot = new Layer("L3") { PlotStyleNameHandle = "BB" };
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { Layer = badLayerPlot } }));

        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { MaterialHandle = "AA" } }));
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { PlotStyleNameType = 3 } }));
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Line(Vector3.Zero, Vector3.UnitX) { PlotStyleNameHandle = "BB" } }));

        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Text("Hi", Vector3.Zero, 2.5) { Thickness = 1.0 } }));

        var badAttDefBlock = new Block("BAD_ATTDEF_R12");
        badAttDefBlock.AttributeDefinitions.Add(new AttributeDefinition("T1") { MaterialHandle = "AA" });
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Insert(badAttDefBlock) }));

        var thickAttDefBlock = new Block("THICK_ATTDEF_R12");
        thickAttDefBlock.AttributeDefinitions.Add(new AttributeDefinition("T1") { Thickness = 2.0 });
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Insert(thickAttDefBlock) }));
    }

    private static void AuditRound5SplineFitOnlyAndMalformedGuards()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // 1. Fit-point-only SPLINE WITHOUT bit 1024 (FitPointCreationMethod omitted)
            new(0, "SPLINE"), new(5, "501"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"), new(70, (short)8), new(71, (short)3),
            new(11, 0.0), new(21, 0.0), new(31, 0.0),
            new(11, 5.0), new(21, 4.0), new(31, 0.0),
            new(11, 10.0), new(21, 0.0), new(31, 0.0),
            // 2. Fit-point-only SPLINE WITH bit 1024 and closed fit endpoints
            new(0, "SPLINE"), new(5, "502"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"), new(70, (short)1035), new(71, (short)3),
            new(11, 1.0), new(21, 1.0), new(31, 0.0),
            new(11, 4.0), new(21, 5.0), new(31, 0.0),
            new(11, 1.0), new(21, 1.0), new(31, 0.0),
            // 3. Malformed SPLINE: degree 3 with only 2 control points and wrong knot count (1 knot)
            new(0, "SPLINE"), new(5, "503"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"), new(70, (short)8), new(71, (short)3),
            new(40, 0.0),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            // 4. Malformed SPLINE: valid degree 2 with 3 control points, wrong knot count (2 knots)
            new(0, "SPLINE"), new(5, "504"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"), new(70, (short)8), new(71, (short)2),
            new(40, 0.0), new(40, 1.0),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(10, 5.0), new(20, 5.0), new(30, 0.0),
            new(10, 10.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-5 spline fixture failed to load");
        var splines = doc.Entities.Splines.ToList();
        Equal(4, splines.Count, "All 4 splines loaded gracefully");

        var fitOnly1 = splines[0];
        Equal(SplineCreationMethod.FitPoints, fitOnly1.CreationMethod, "Fit-point-only spline inferred FitPoints method without bit 1024");
        Equal(0, fitOnly1.ControlPoints.Length, "Fit-point-only spline has 0 control points");
        Check(fitOnly1.Knots != null && fitOnly1.Knots.Length == 0, "Fit-point-only spline Knots is non-null empty");
        Check(fitOnly1.Weights != null && fitOnly1.Weights.Length == 0, "Fit-point-only spline Weights is non-null empty");
        Equal(3, fitOnly1.FitPoints.Count, "Fit-point-only spline preserved 3 fit points");
        Equal(false, fitOnly1.IsClosed, "Open fit-point-only spline IsClosed is false");

        var fitOnly2 = splines[1];
        Equal(true, fitOnly2.IsClosed, "Closed fit-point-only spline IsClosed is true");
        var fitClone = (Spline)fitOnly2.Clone();
        Check(fitClone.Knots != null && fitClone.Weights != null, "Cloned fit-point-only spline has non-null Knots/Weights");
        fitClone.Reverse();
        Equal(3, fitClone.FitPoints.Count, "Reversed fit-point-only spline preserved fit points");

        Equal((short)1, splines[2].Degree, "Under-controlled spline degree clamped to ctrlPoints.Count - 1");
        Equal(4, splines[2].Knots.Length, "Under-controlled spline synthesized valid knot vector");
        Equal(6, splines[3].Knots.Length, "Wrong-knot-count spline synthesized valid knot vector");

        // Verify save/reload with both LegacyOmit and RequireRepresentable count policies (ASCII + Binary)
        foreach (DxfSplineCountPolicy policy in new[] { DxfSplineCountPolicy.LegacyOmit, DxfSplineCountPolicy.RequireRepresentable })
        {
            doc.SplineCountPolicy = policy;
            foreach (bool binary in new[] { false, true })
            {
                using var ms = new MemoryStream();
                Check(doc.Save(ms, binary), $"Fit-point-only spline save failed ({policy}, binary={binary})");
                ms.Position = 0;
                var reloaded = DxfDocument.Load(ms) ?? throw new InvalidOperationException("Fit-point-only spline reload failed");
                Equal(4, reloaded.Entities.Splines.Count(), "Reloaded spline count");
                Equal(3, reloaded.Entities.Splines.First().FitPoints.Count, "Reloaded fit-point-only spline fit points");
            }
        }
    }

    private static void AuditRound5Objects102ControlAndDeferredResolution()
    {
        // Place IMAGEDEF, GROUP, and DWFDEFINITION BEFORE their owning DICTIONARY records in OBJECTS,
        // and include {ACAD_REACTORS, {ACAD_XDICTIONARY, and {CUSTOM_CTRL groups with inner 330 tags.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "E1"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 5.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            // Deferred IMAGEDEF appearing before ACAD_IMAGE_DICT
            new(0, "IMAGEDEF"), new(5, "D101"),
            new(330, "D201"),
            new(102, "{ACAD_REACTORS"), new(330, "E1"), new(330, "D201"), new(102, "}"),
            new(102, "{ACAD_XDICTIONARY"), new(360, "FFFF3"), new(102, "}"),
            new(102, "{CUSTOM_CTRL"), new(330, "E1"), new(102, "}"),
            new(100, "AcDbRasterImageDef"), new(1, "photo.png"),
            new(10, 100.0), new(20, 50.0), new(11, 1.0), new(21, 1.0), new(281, (short)0),
            // Deferred GROUP appearing before ACAD_GROUP
            new(0, "GROUP"), new(5, "D102"),
            new(330, "D202"),
            new(102, "{ACAD_REACTORS"), new(330, "E1"), new(102, "}"),
            new(102, "{CUSTOM_CTRL"), new(330, "E1"), new(102, "}"),
            new(100, "AcDbGroup"), new(300, "Deferred group desc"), new(70, (short)0), new(71, (short)1), new(340, "E1"),
            // Deferred DWFDEFINITION appearing before ACAD_DWFDEFINITIONS
            new(0, "DWFDEFINITION"), new(5, "D103"),
            new(330, "D203"),
            new(102, "{ACAD_REACTORS"), new(330, "E1"), new(102, "}"),
            new(102, "{ACAD_XDICTIONARY"), new(360, "FFFF8"), new(102, "}"),
            new(100, "AcDbUnderlayDefinition"), new(1, "sheet_bundle.dwfx"), new(2, "PlanSheetA"),
            // Root and owning DICTIONARY records placed AFTER the definitions
            new(0, "DICTIONARY"), new(5, "D200"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_IMAGE_DICT"), new(350, "D201"),
            new(3, "ACAD_GROUP"), new(350, "D202"),
            new(3, "ACAD_DWFDEFINITIONS"), new(350, "D203"),
            new(0, "DICTIONARY"), new(5, "D201"), new(330, "D200"), new(100, "AcDbDictionary"),
            new(3, "IMG_LATE"), new(350, "D101"),
            new(0, "DICTIONARY"), new(5, "D202"), new(330, "D200"), new(100, "AcDbDictionary"),
            new(3, "GRP_LATE"), new(350, "D102"),
            new(0, "DICTIONARY"), new(5, "D203"), new(330, "D200"), new(100, "AcDbDictionary"),
            new(3, "DWF_LATE"), new(350, "D103"),
            new(0, "DICTIONARY"), new(5, "FFFF3"), new(330, "D101"), new(100, "AcDbDictionary"),
            new(0, "DICTIONARY"), new(5, "FFFF8"), new(330, "D103"), new(100, "AcDbDictionary"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Deferred OBJECTS fixture failed to load");
        Check(doc.ImageDefinitions.Contains("IMG_LATE"), "Deferred IMAGEDEF resolved despite appearing before DICTIONARY and having 102 groups");
        Equal("photo.png", doc.ImageDefinitions["IMG_LATE"].File, "Deferred IMAGEDEF file");

        Check(doc.Groups.Contains("GRP_LATE"), "Deferred GROUP resolved despite appearing before DICTIONARY and having 102 groups");
        Equal("Deferred group desc", doc.Groups["GRP_LATE"].Description, "Deferred GROUP description");
        Equal(1, doc.Groups["GRP_LATE"].Entities.Count, "Deferred GROUP entity membership");

        Check(doc.UnderlayDwfDefinitions.Contains("DWF_LATE"), "Deferred DWFDEFINITION resolved despite appearing before DICTIONARY and having 102 groups");
        Equal("sheet_bundle.dwfx", doc.UnderlayDwfDefinitions["DWF_LATE"].File, "Deferred DWFDEFINITION .dwfx file preserved");
        Equal("PlanSheetA", doc.UnderlayDwfDefinitions["DWF_LATE"].Sheet, "Deferred DWFDEFINITION sheet preserved");
    }

    private static void AuditRound5PostProcessViewportLeaderDStyleGuards()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1024"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // Non-polygonal REGION clipping boundary target (R2010 SAT)
            new(0, "REGION"), new(5, "601"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbModelerGeometry"), new(70, (short)1), new(1, "700 0 1 0"),
            // Degenerate 0-vertex LWPOLYLINE clipping boundary target
            new(0, "LWPOLYLINE"), new(5, "602"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbPolyline"), new(90, 0), new(70, (short)1),
            // Fit-point-only SPLINE clipping boundary target
            new(0, "SPLINE"), new(5, "603"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbSpline"), new(70, (short)8), new(71, (short)3),
            new(11, 0.0), new(21, 0.0), new(31, 0.0), new(11, 5.0), new(21, 5.0), new(31, 0.0),
            // Viewport clipped by REGION (must preserve Center.Z, Width, Height)
            new(0, "VIEWPORT"), new(5, "611"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbViewport"),
            new(10, 12.5), new(20, 24.5), new(30, 7.25),
            new(40, 80.0), new(41, 60.0), new(68, (short)2), new(69, (short)2),
            new(90, 65536), new(340, "601"),
            // Viewport clipped by empty LWPOLYLINE
            new(0, "VIEWPORT"), new(5, "612"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbViewport"),
            new(10, 1.0), new(20, 2.0), new(30, 3.5),
            new(40, 20.0), new(41, 15.0), new(68, (short)2), new(69, (short)3),
            new(90, 65536), new(340, "602"),
            // Viewport clipped by fit-point-only SPLINE
            new(0, "VIEWPORT"), new(5, "613"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbViewport"),
            new(10, 4.0), new(20, 5.0), new(30, 6.25),
            new(40, 30.0), new(41, 25.0), new(68, (short)2), new(69, (short)4),
            new(90, 65536), new(340, "603"),
            // LINE referenced by LEADER 340 (invalid annotation entity type)
            new(0, "LINE"), new(5, "620"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 5.0), new(21, 0.0), new(31, 0.0),
            // LEADER pointing 340 to LINE + valid DSTYLE override
            new(0, "LEADER"), new(5, "621"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbLeader"), new(3, "Standard"), new(76, (short)2),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(340, "620"),
            new(1001, "ACAD"), new(1000, "DSTYLE"), new(1002, "{"),
            new(1070, (short)140), new(1040, 4.25),
            new(1002, "}"),
            // DIMENSION with valid DSTYLE override
            new(0, "DIMENSION"), new(5, "622"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)32),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDbAlignedDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(100, "AcDbRotatedDimension"),
            new(1001, "ACAD"), new(1000, "DSTYLE"), new(1002, "{"),
            new(1070, (short)140), new(1040, 6.75),
            new(1002, "}"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("PostProcesses guard fixture failed to load");
        var vps = doc.Entities.Viewports.ToList();
        Equal(3, vps.Count, "All 3 guarded viewports loaded");
        Near(7.25, vps[0].Center.Z, "REGION-clipped viewport preserved Center.Z");
        Near(80.0, vps[0].Width, "REGION-clipped viewport preserved Width");
        Near(60.0, vps[0].Height, "REGION-clipped viewport preserved Height");
        Check(vps[0].ClippingBoundary is Region, "REGION clipping boundary attached");
        var vpClone = (Viewport)vps[0].Clone();
        Near(7.25, vpClone.Center.Z, "Cloned REGION-clipped viewport preserved Center.Z");
        Near(3.5, vps[1].Center.Z, "Empty-polyline-clipped viewport preserved Center.Z");
        Near(6.25, vps[2].Center.Z, "Fit-spline-clipped viewport preserved Center.Z");

        var leader = doc.Entities.Leaders.Single();
        Check(leader.Annotation == null, "Leader ignored non-annotation LINE 340 target");
        Near(4.25, (double)leader.StyleOverrides[DimensionStyleOverrideType.TextHeight].Value, "Leader duplicate DSTYLE override used last value");

        var dim = doc.Entities.Dimensions.Single();
        Near(6.75, (double)dim.StyleOverrides[DimensionStyleOverrideType.TextHeight].Value, "Dimension DSTYLE override applied");

        // Verify DimensionStyleOverrideDictionary.AddOrReplaceRange overwrites duplicate override types cleanly.
        var addOrReplace = typeof(netDxf.Collections.DimensionStyleOverrideDictionary).GetMethod(
            "AddOrReplaceRange", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
        addOrReplace.Invoke(dim.StyleOverrides, new object[]
        {
            new[]
            {
                new DimensionStyleOverride(DimensionStyleOverrideType.TextHeight, 8.5),
                new DimensionStyleOverride(DimensionStyleOverrideType.TextHeight, 9.25)
            }
        });
        Near(9.25, (double)dim.StyleOverrides[DimensionStyleOverrideType.TextHeight].Value, "AddOrReplaceRange overwrote duplicate override type");
    }

    private static void AuditRound5AciColorHeaderDimStyleMLineUcsDimdsep()
    {
        // Public UCS constructor and SetAxis reject zero vectors instead of producing NaN.
        Throws<ArgumentException>(() => _ = new UCS("ZERO_X", Vector3.Zero, Vector3.Zero, Vector3.UnitY));
        Throws<ArgumentException>(() => _ = new UCS("ZERO_Y", Vector3.Zero, Vector3.UnitX, Vector3.Zero));
        var validUcs = new UCS("VALID");
        Throws<ArgumentException>(() => validUcs.SetAxis(Vector3.Zero, Vector3.UnitY));

        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$AUPREC"), new(70, (short)99),
            new(9, "$CECOLOR"), new(62, (short)-5),
            new(9, "$CELTSCALE"), new(40, 0.0),
            new(9, "$LTSCALE"), new(40, -2.0),
            new(9, "$CELTYPE"), new(6, ""),
            new(9, "$CLAYER"), new(8, ""),
            new(9, "$PLINEGEN"), new(70, (short)7),
            new(9, "$PSLTSCALE"), new(70, (short)-3),
            new(9, "$UCSXDIR"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(9, "$UCSYDIR"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "UCS"), new(5, "A1"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "UCS"), new(5, "A2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbUCSTableRecord"),
            new(2, "ZERO_UCS"), new(70, (short)0),
            new(10, 1.0), new(20, 2.0), new(30, 3.0),
            new(11, 0.0), new(21, 0.0), new(31, 0.0),
            new(12, 0.0), new(22, 0.0), new(32, 0.0),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "DIMSTYLE"), new(5, "A3"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "DIMSTYLE"), new(105, "A4"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbDimStyleTableRecord"),
            new(2, "GUARDED_DS"), new(70, (short)0),
            new(49, -5.0),
            new(69, (short)2), new(70, (short)999),
            new(176, (short)-10), new(177, (short)500), new(178, (short)-1),
            new(275, (short)4), // SurveyorUnits -> fallback
            new(278, (short)0), // DIMDSEP=0 -> '.'
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "B1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "BLK_A"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "B2"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "LINE"), new(5, "E1"), new(100, "AcDbEntity"), new(8, "0"), new(62, (short)999),
            new(100, "AcDbLine"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "INSERT"), new(5, "E2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(2, "BLK_A"), new(66, (short)1), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "E3"), new(100, "AcDbEntity"), new(8, "0"), new(62, (short)-7),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.0), new(1, "VAL"),
            new(100, "AcDbAttribute"), new(2, "TAG"), new(70, (short)0),
            new(0, "SEQEND"), new(5, "E4"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "LEADER"), new(5, "E5"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbLeader"), new(3, "GUARDED_DS"), new(76, (short)2), new(77, (short)999),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(10, 5.0), new(20, 5.0), new(30, 0.0),
            new(1001, "ACAD"), new(1000, "DSTYLE"), new(1002, "{"),
            new(1070, (short)69), new(1070, (short)2),
            new(1070, (short)70), new(1070, (short)999),
            new(1070, (short)176), new(1070, (short)-9),
            new(1070, (short)177), new(1070, (short)500),
            new(1070, (short)178), new(1070, (short)-2),
            new(1070, (short)278), new(1070, (short)0),
            new(1002, "}"),
            new(0, "POLYLINE"), new(5, "E6"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDb3dPolyline"), new(66, (short)1), new(70, (short)8),
            new(0, "VERTEX"), new(5, "E7"), new(330, "E6"), new(100, "AcDbEntity"), new(8, "0"), new(62, (short)-4),
            new(100, "AcDbVertex"), new(100, "AcDb3dPolylineVertex"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(70, (short)32),
            new(0, "SEQEND"), new(5, "E8"), new(330, "E6"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "VIEWPORT"), new(5, "E9"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbViewport"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(40, 10.0), new(41, 10.0), new(68, (short)-5), new(69, (short)2),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "F1"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_MLINESTYLE"), new(350, "F2"),
            new(0, "DICTIONARY"), new(5, "F2"), new(330, "F1"), new(100, "AcDbDictionary"),
            new(3, "NO_G71"), new(350, "F3"),
            // MLINESTYLE with out-of-range fillColor 62 AND omitted group 71
            new(0, "MLINESTYLE"), new(5, "F3"), new(330, "F2"), new(100, "AcDbMlineStyle"),
            new(2, "NO_G71"), new(62, (short)999),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Guarded setters fixture failed to load");
        Check(!double.IsNaN(doc.DrawingVariables.CurrentUCS.XAxis.X), "Header CurrentUCS XAxis is finite");
        Equal(Vector3.UnitX, doc.DrawingVariables.CurrentUCS.XAxis, "Zero header UCSXDIR fell back to UnitX");
        Equal(Vector3.UnitX, doc.UCSs["ZERO_UCS"].XAxis, "Zero UCS table XAxis fell back to UnitX");
        Equal(Vector3.UnitY, doc.UCSs["ZERO_UCS"].YAxis, "Zero UCS table YAxis fell back to UnitY");
        Equal((short)0, doc.DrawingVariables.AUprec, "Invalid $AUPREC guarded");
        Check(doc.DrawingVariables.CeLtScale > 0.0 && doc.DrawingVariables.LtScale > 0.0, "Non-positive scales guarded");
        Check(!string.IsNullOrEmpty(doc.DrawingVariables.CeLtype) && !string.IsNullOrEmpty(doc.DrawingVariables.CLayer), "Empty $CELTYPE/$CLAYER guarded");

        var ds = doc.DimensionStyles["GUARDED_DS"];
        Equal('.', ds.DecimalSeparator, "DIMDSEP=0 decoded as '.' in DIMSTYLE");
        Check(ds.ExtLineFixedLength >= 0.0, "Negative dimfxl guarded");
        Check(ds.DimAngularUnits != netDxf.Units.AngleUnitType.SurveyorUnits, "SurveyorUnits guarded in DIMSTYLE");

        var leader = doc.Entities.Leaders.Single();
        Equal('.', (char)leader.StyleOverrides[DimensionStyleOverrideType.DecimalSeparator].Value, "DIMDSEP=0 decoded as '.' in DSTYLE override");

        Equal((short)-1, doc.Entities.Viewports.Single().Stacking, "Viewport Stacking < -1 clamped to -1");
        Equal(2, doc.MlineStyles["NO_G71"].Elements.Count, "Omitted MLINESTYLE group 71 received default 2 elements");
    }

    private static void AuditRound5AsciiFramingNonEntityStrings()
    {
        var doc = new DxfDocument(DxfVersion.AutoCad2018);
        doc.DrawingVariables.LastSavedBy = "User\r\nName\0End";
        doc.DrawingVariables.AddCustomVariable(new HeaderVariable("$CUSTOMSTR", 1, "Val1\nVal2\0X"));

        var layer = new Layer("FRAMING_LAYER") { Description = "L1\r\nL2\0L3" };
        doc.Layers.Add(layer);
        var lt = new Linetype("FRAMING_LT") { Description = "LT1\nLT2\0" };
        doc.Linetypes.Add(lt);
        var blk = new Block("FRAMING_BLK") { Description = "B1\rB2\0" };
        doc.Blocks.Add(blk);
        var grp = new Group("FRAMING_GRP") { Description = "G1\r\nG2\0" };
        doc.Groups.Add(grp);
        var mls = new MLineStyle("FRAMING_MLS", "M1\nM2\0");
        doc.MlineStyles.Add(mls);
        var ls = new LayerState("FRAMING_LS") { Description = "LS1\r\nLS2\0" };
        doc.Layers.StateManager.Add(ls);
        var ds = new DimensionStyle("FRAMING_DS") { DimPrefix = "P1\nP2\0", DimSuffix = "S1\r\nS2" };
        doc.DimensionStyles.Add(ds);

        var line = new Line(Vector3.Zero, Vector3.UnitX);
        var xd = new XData(new ApplicationRegistry("FRAMING_APP"));
        xd.XDataRecord.Add(new XDataRecord(XDataCode.String, "XD1\r\nXD2\0XD3"));
        line.XData.Add(xd);
        doc.Entities.Add(line);

        var vp = new Viewport(Vector2.Zero, new Vector2(10, 10))
        {
            PlotStyleSheet = "plot\r\nsheet.ctb\0",
            AmbientLightColorName = "Amb\nColor\0"
        };
        doc.Entities.Add(vp);

        using var ms = new MemoryStream();
        Check(doc.Save(ms, false), "ASCII save with non-entity control chars failed");
        ms.Position = 0;
        var raw = DxfRawDocument.Load(ms);
        Check(raw.Tags.Count > 20, "ASCII DXF framing stayed completely valid");
        ms.Position = 0;
        var reloaded = DxfDocument.Load(ms) ?? throw new InvalidOperationException("Reload after ASCII framing sanitization failed");
        Equal("User NameEnd", reloaded.DrawingVariables.LastSavedBy, "LastSavedBy sanitized cleanly");
        Equal("L1 L2L3", reloaded.Layers["FRAMING_LAYER"].Description, "Layer.Description sanitized cleanly");
        Equal("XD1 XD2XD3", reloaded.Entities.Lines.Single().XData["FRAMING_APP"].XDataRecord.Single().Value, "XData 1000 sanitized cleanly");
        Equal("plot sheet.ctb", reloaded.Entities.Viewports.Single().PlotStyleSheet, "Viewport.PlotStyleSheet sanitized cleanly");

        // Entity text strings MUST STILL strictly throw InvalidDataException on \r/\n/\0!
        var badTextDoc = new DxfDocument(DxfVersion.AutoCad2018);
        badTextDoc.Entities.Add(new Text("Line1\nLine2", Vector3.Zero, 2.5));
        using var badMs = new MemoryStream();
#if DEBUG
        Throws<InvalidDataException>(() => badTextDoc.Save(badMs, false));
#else
        Check(!badTextDoc.Save(badMs, false), "ValidateEntityTextString must still reject newline in TEXT");
#endif
    }

    private static void AuditRound5SubclassesUnitsLayerDimadecVp281()
    {
        // 1. Derived trailing 100 subclasses with conflicting tags + trailing 1001 XData,
        //    $INSUNITS before $LUNITS, Layer omitted group 6, DIMSTYLE DIMADEC=-1 vs -5.
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$INSUNITS"), new(70, (short)4), // Millimeters BEFORE $LUNITS
            new(9, "$LUNITS"), new(70, (short)4),   // Architectural AFTER $INSUNITS
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "LAYER"), new(5, "A1"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LAYER"), new(5, "A2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "NO_G6_LAYER"), new(70, (short)0), new(62, (short)3),
            new(100, "AcDbCustomLayerExt"), new(2, "BOGUS_NAME"), new(62, (short)1),
            new(1001, "SUB_APP"), new(1000, "layer_xd"),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "DIMSTYLE"), new(5, "A3"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "DIMSTYLE"), new(105, "D1"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbDimStyleTableRecord"),
            new(2, "ADEC_NEG1"), new(70, (short)0), new(179, (short)-1),
            new(100, "AcDbCustomDimStyleExt"), new(179, (short)7),
            new(1001, "SUB_APP"), new(1000, "ds_xd"),
            new(0, "DIMSTYLE"), new(105, "D2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbDimStyleTableRecord"),
            new(2, "ADEC_BAD"), new(70, (short)0), new(179, (short)-5),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // LINE with unknown trailing subclass overwriting 10/11 + trailing XData
            new(0, "LINE"), new(5, "E1"), new(100, "AcDbEntity"), new(8, "NO_G6_LAYER"),
            new(100, "AcDbLine"), new(10, 1.0), new(20, 2.0), new(30, 0.0), new(11, 5.0), new(21, 6.0), new(31, 0.0),
            new(100, "AcDbCustomLine"), new(10, 999.0), new(11, 888.0),
            new(1001, "SUB_APP"), new(1000, "line_xd"),
            // ARC with valid AcDbCircle -> AcDbArc chain + trailing unknown subclass
            new(0, "ARC"), new(5, "E2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbCircle"), new(10, 3.0), new(20, 4.0), new(30, 0.0), new(40, 10.0),
            new(100, "AcDbArc"), new(50, 15.0), new(51, 75.0),
            new(100, "AcDbCustomArc"), new(40, 999.0), new(50, 180.0),
            new(1001, "SUB_APP"), new(1000, "arc_xd"),
            // TEXT with repeated AcDbText + trailing unknown subclass
            new(0, "TEXT"), new(5, "E3"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 3.0), new(1, "KEEP_ME"),
            new(100, "AcDbText"), new(73, (short)0),
            new(100, "AcDbCustomText"), new(1, "CLOBBER"), new(40, 99.0),
            new(1001, "SUB_APP"), new(1000, "text_xd"),
            // MTEXT with trailing unknown subclass
            new(0, "MTEXT"), new(5, "E4"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbMText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "MTEXT_OK"),
            new(100, "AcDbCustomMText"), new(1, "EXTRA_JUNK"), new(40, 99.0),
            new(1001, "SUB_APP"), new(1000, "mtext_xd"),
            // HATCH with trailing unknown subclass
            new(0, "HATCH"), new(5, "E5"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbHatch"), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(210, 0.0), new(220, 0.0), new(230, 1.0), new(2, "SOLID"), new(70, (short)1), new(71, (short)0), new(91, 0),
            new(100, "AcDbCustomHatch"), new(2, "BOGUS_PAT"), new(70, (short)0),
            new(1001, "SUB_APP"), new(1000, "hatch_xd"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-5 P1 fixture failed to load");

        Equal(netDxf.Units.DrawingUnits.Millimeters, doc.DrawingVariables.InsUnits, "$LUNITS must not clobber earlier $INSUNITS");
        Equal(Linetype.Continuous.Name, doc.Layers["NO_G6_LAYER"].Linetype.Name, "Omitted LAYER group 6 defaults to Continuous");
        Equal((short)3, doc.Layers["NO_G6_LAYER"].Color.Index, "Layer unknown trailing subclass isolated");
        Equal("layer_xd", doc.Layers["NO_G6_LAYER"].XData["SUB_APP"].XDataRecord.Single().Value, "Layer trailing XData preserved");

        Equal((short)-1, doc.DimensionStyles["ADEC_NEG1"].AngularPrecision, "DIMADEC=-1 preserved and isolated from trailing subclass");
        Equal(DimensionStyle.Default.AngularPrecision, doc.DimensionStyles["ADEC_BAD"].AngularPrecision, "DIMADEC < -1 clamped to default");
        Equal("ds_xd", doc.DimensionStyles["ADEC_NEG1"].XData["SUB_APP"].XDataRecord.Single().Value, "DIMSTYLE trailing XData preserved");

        var line = doc.Entities.Lines.Single();
        Near(1.0, line.StartPoint.X, "LINE isolated from trailing subclass");
        Equal("line_xd", line.XData["SUB_APP"].XDataRecord.Single().Value, "LINE trailing XData preserved");

        var arc = doc.Entities.Arcs.Single();
        Near(10.0, arc.Radius, "ARC radius preserved across AcDbCircle->AcDbArc and isolated from trailing subclass");
        Near(15.0, arc.StartAngle, "ARC startAngle preserved");
        Equal("arc_xd", arc.XData["SUB_APP"].XDataRecord.Single().Value, "ARC trailing XData preserved");

        var text = doc.Entities.Texts.Single();
        Equal("KEEP_ME", text.Value, "TEXT isolated from trailing subclass");
        Equal("text_xd", text.XData["SUB_APP"].XDataRecord.Single().Value, "TEXT trailing XData preserved");

        var mtext = doc.Entities.MTexts.Single();
        Equal("MTEXT_OK", mtext.Value, "MTEXT isolated from trailing subclass");
        Equal("mtext_xd", mtext.XData["SUB_APP"].XDataRecord.Single().Value, "MTEXT trailing XData preserved");

        var hatch = doc.Entities.Hatches.Single();
        Equal("SOLID", hatch.Pattern.Name, "HATCH isolated from trailing subclass");
        Equal("hatch_xd", hatch.XData["SUB_APP"].XDataRecord.Single().Value, "HATCH trailing XData preserved");

        // 2. Viewport group 281 RenderMode round-trips on R2000 and R2004!
        foreach (DxfVersion version in new[] { DxfVersion.AutoCad2000, DxfVersion.AutoCad2004 })
        {
            var vpDoc = new DxfDocument(version);
            vpDoc.Entities.Add(new Viewport(Vector2.Zero, new Vector2(50, 40)) { RenderMode = 3 });
            using var ms = new MemoryStream();
            Check(vpDoc.Save(ms, false), $"Viewport 281 save failed on {version}");
            ms.Position = 0;
            var reloadedVpDoc = DxfDocument.Load(ms) ?? throw new InvalidOperationException("Viewport 281 reload failed");
            Equal((short?)3, reloadedVpDoc.Entities.Viewports.Single().RenderMode, $"Viewport 281 round-tripped on {version}");
        }
    }

    private static void AuditRound5LeaderMLineDwfDimModelEdgeCases()
    {
        // 1. Leader.TransformBy: Offset uses 0.0 elevation, Direction & BlockOffset transformed, WriteLeader zero-guards Direction.
        var leader = new Leader(new[] { new Vector2(0, 0), new Vector2(10, 0) })
        {
            Elevation = 50.0,
            Offset = new Vector2(2.0, 0.0),
            Direction = Vector2.UnitX,
            BlockOffset = new Vector3(1.0, 0.0, 0.0)
        };
        // Rotate 90 degrees around Z: Offset (2,0) -> (0,2), Direction (1,0) -> (0,1), BlockOffset (1,0,0) -> (0,1,0)
        leader.TransformBy(Matrix3.RotationZ(MathHelper.HalfPI), Vector3.Zero);
        Near(0.0, leader.Offset.X, "Transformed Leader.Offset.X");
        Near(2.0, leader.Offset.Y, "Transformed Leader.Offset.Y");
        Near(0.0, leader.Direction.X, "Transformed Leader.Direction.X");
        Near(1.0, leader.Direction.Y, "Transformed Leader.Direction.Y");
        Near(0.0, leader.BlockOffset!.Value.X, "Transformed Leader.BlockOffset.X");
        Near(1.0, leader.BlockOffset!.Value.Y, "Transformed Leader.BlockOffset.Y");

        // Out-of-plane 90 deg rotation around X with huge Elevation=50: Offset (0,0) stays (0,0), not polluted by Elevation!
        var elevatedLeader = new Leader(new[] { new Vector2(0, 0), new Vector2(10, 0) })
        {
            Elevation = 50.0,
            Offset = Vector2.Zero
        };
        elevatedLeader.TransformBy(Matrix3.RotationX(MathHelper.HalfPI), Vector3.Zero);
        Near(0.0, elevatedLeader.Offset.X, "Zero Leader.Offset unaffected by Elevation under out-of-plane rotation X");
        Near(0.0, elevatedLeader.Offset.Y, "Zero Leader.Offset unaffected by Elevation under out-of-plane rotation Y");

        // 2. MLINE trailing 210/220/230 + out-of-order MLINESTYLE elements + DIMENSION 72 & post-subclass 210 + ATTRIB empty 7 & Aligned/Fit rotation
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$TEXTSTYLE"), new(7, "HEADER_STYLE"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "STYLE"), new(5, "A10"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "STYLE"), new(5, "A11"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbTextStyleTableRecord"),
            new(2, "HEADER_STYLE"), new(70, (short)0), new(40, 0.0), new(41, 1.0), new(50, 0.0), new(71, (short)0), new(42, 2.5), new(3, "txt.shx"),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "LTYPE"), new(5, "A20"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LTYPE"), new(5, "A21"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLinetypeTableRecord"),
            new(2, "DASHED_ML"), new(70, (short)0), new(3, "Dashed"), new(72, (short)65), new(73, (short)0), new(40, 0.0),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "B1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "ATTR_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "B2"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // MLINE with trailing 210/220/230=(0,0,-1) AFTER group 11 vertexes
            new(0, "MLINE"), new(5, "C1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbMline"), new(2, "REORDERED_MLS"), new(40, 1.0), new(70, (short)0), new(71, (short)1),
            new(72, (short)2), new(73, (short)2),
            new(11, 10.0), new(21, 20.0), new(31, 5.0),
            new(12, 1.0), new(22, 0.0), new(32, 0.0),
            new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)0), new(75, (short)0), new(74, (short)0), new(75, (short)0),
            new(11, 20.0), new(21, 20.0), new(31, 5.0),
            new(12, 1.0), new(22, 0.0), new(32, 0.0),
            new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)0), new(75, (short)0), new(74, (short)0), new(75, (short)0),
            new(210, 0.0), new(220, 0.0), new(230, -1.0),
            // DIMENSION with 72=3 (Multiple -> AtLeast) and post-subclass 210/220/230=(0,0,-1)
            new(0, "DIMENSION"), new(5, "C2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)32), new(72, (short)3),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDbAlignedDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(100, "AcDbRotatedDimension"),
            new(210, 0.0), new(220, 0.0), new(230, -1.0),
            // Aligned TEXT with omitted group 50 -> Rotation derived from (second - first) = (0, 10) -> 90 deg
            new(0, "TEXT"), new(5, "C3"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.0), new(1, "ALIGNED_TXT"),
            new(72, (short)3), new(11, 0.0), new(21, 10.0), new(31, 0.0),
            new(100, "AcDbText"), new(73, (short)0),
            // INSERT + Fit ATTRIB with empty group 7 (-> HEADER_STYLE) and omitted group 50 -> 45 deg
            new(0, "INSERT"), new(5, "C4"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(2, "ATTR_BLK"), new(66, (short)1), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "C5"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.0), new(1, "FIT_VAL"), new(7, ""),
            new(100, "AcDbAttribute"), new(2, "FIT_TAG"), new(70, (short)0),
            new(72, (short)5), new(11, 10.0), new(21, 10.0), new(31, 0.0), new(74, (short)0),
            new(0, "SEQEND"), new(5, "C6"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "F1"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_MLINESTYLE"), new(350, "F2"),
            new(0, "DICTIONARY"), new(5, "F2"), new(330, "F1"), new(100, "AcDbDictionary"),
            new(3, "REORDERED_MLS"), new(350, "F3"),
            // MLINESTYLE with out-of-order 6 -> 420 -> 62 per 49 element
            new(0, "MLINESTYLE"), new(5, "F3"), new(330, "F2"), new(100, "AcDbMlineStyle"),
            new(2, "REORDERED_MLS"), new(71, (short)2),
            new(49, 0.5), new(6, "DASHED_ML"), new(420, 0x112233), new(62, (short)1),
            new(49, -0.5), new(6, "DASHED_ML"), new(62, (short)5),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        using var input = new MemoryStream(RawFixtureBytes(tags, false));
        var doc = DxfDocument.Load(input) ?? throw new InvalidOperationException("Round-5 edge-case fixture failed to load");

        var mline = doc.Entities.MLines.Single();
        Equal(new Vector3(0.0, 0.0, -1.0), mline.Normal, "MLINE trailing normal read");
        Near(-5.0, mline.Elevation, "MLINE vertexes transformed using trailing 210/220/230 normal");
        Near(-10.0, mline.Vertexes[0].Position.X, "MLINE OCS X reflects (0,0,-1) normal");

        var mlStyle = doc.MlineStyles["REORDERED_MLS"];
        Equal(2, mlStyle.Elements.Count, "Out-of-order MLINESTYLE element count");
        Equal("DASHED_ML", mlStyle.Elements[0].Linetype.Name, "Out-of-order MLINESTYLE element 0 linetype");
        Check(mlStyle.Elements[0].Color.UseTrueColor && (AciColor.ToTrueColor(mlStyle.Elements[0].Color) & 0xFFFFFF) == 0x112233, "Out-of-order MLINESTYLE element 0 true color preserved");
        Equal((short)5, mlStyle.Elements[1].Color.Index, "Out-of-order MLINESTYLE element 1 ACI color");

        var dim = doc.Entities.Dimensions.Single();
        Equal(MTextLineSpacingStyle.AtLeast, dim.LineSpacingStyle, "DIMENSION 72=3 normalized to AtLeast");
        Equal(new Vector3(0.0, 0.0, -1.0), dim.Normal, "DIMENSION post-subclass 210/220/230 preserved");

        Near(90.0, doc.Entities.Texts.Single().Rotation, "Aligned TEXT without group 50 derived 90 deg rotation");
        var attr = doc.Entities.Inserts.Single().Attributes.Single();
        Equal("HEADER_STYLE", attr.Style.Name, "ATTRIB empty group 7 fell back to $TEXTSTYLE");
        Near(45.0, attr.Rotation, "Fit ATTRIB without group 50 derived 45 deg rotation");

        // 3. UnderlayDwfDefinition .dwfx + Sheet round-trip (ASCII + Binary)
        var dwfDef = new UnderlayDwfDefinition("DWF_SHEET", "model.dwfx") { Sheet = "Elevation_01" };
        Equal("Elevation_01", ((UnderlayDwfDefinition)dwfDef.Clone()).Sheet, "Cloned UnderlayDwfDefinition.Sheet");
        foreach (bool binary in new[] { false, true })
        {
            var dwfDoc = new DxfDocument(DxfVersion.AutoCad2018);
            dwfDoc.Entities.Add(new Underlay((UnderlayDwfDefinition)dwfDef.Clone()));
            using var ms = new MemoryStream();
            Check(dwfDoc.Save(ms, binary), "UnderlayDwfDefinition .dwfx save failed");
            ms.Position = 0;
            var loadedDwf = DxfDocument.Load(ms) ?? throw new InvalidOperationException("UnderlayDwfDefinition reload failed");
            Equal("model.dwfx", loadedDwf.UnderlayDwfDefinitions["DWF_SHEET"].File, "UnderlayDwfDefinition .dwfx file round-tripped");
            Equal("Elevation_01", loadedDwf.UnderlayDwfDefinitions["DWF_SHEET"].Sheet, "UnderlayDwfDefinition Sheet round-tripped");
        }

        // 4. Insert.Explode preserves Attribute.Thickness, CommonData, XData and non-uniform Ellipse metadata
        var expBlock = new Block("EXP_META_BLK");
        var expCircle = new Circle(Vector3.Zero, 5.0) { ColorName = "Book$Blue", ShadowMode = EntityShadowMode.Cast, ProxyGraphics = new byte[] { 7, 8 } };
        var expCircleXd = new XData(new ApplicationRegistry("EXP_APP"));
        expCircleXd.XDataRecord.Add(new XDataRecord(XDataCode.String, "circle_xd"));
        expCircle.XData.Add(expCircleXd);
        expBlock.Entities.Add(expCircle);
        var expAttDef = new AttributeDefinition("A1") { Value = "Hello", Thickness = 3.25 };
        expBlock.AttributeDefinitions.Add(expAttDef);
        var expIns = new Insert(expBlock) { Scale = new Vector3(2.0, 1.0, 1.0) };
        var insAttr = expIns.Attributes.AttributeWithTag("A1");
        insAttr.Thickness = 3.25;
        insAttr.ColorName = "Book$Red";
        insAttr.ShadowMode = EntityShadowMode.Receive;
        insAttr.ProxyGraphics = new byte[] { 9, 10 };
        var attrXd = new XData(new ApplicationRegistry("EXP_APP"));
        attrXd.XDataRecord.Add(new XDataRecord(XDataCode.String, "attr_xd"));
        insAttr.XData.Add(attrXd);
        var exploded = expIns.Explode();
        var expEllipse = exploded.OfType<Ellipse>().Single();
        Equal("Book$Blue", expEllipse.ColorName, "Exploded non-uniform Ellipse preserved ColorName");
        Equal(EntityShadowMode.Cast, expEllipse.ShadowMode, "Exploded non-uniform Ellipse preserved ShadowMode");
        Equal("circle_xd", expEllipse.XData["EXP_APP"].XDataRecord.Single().Value, "Exploded non-uniform Ellipse preserved XData");
        var expText = exploded.OfType<Text>().Single();
        Near(3.25, expText.Thickness, "Exploded Attribute preserved Thickness");
        Equal("Book$Red", expText.ColorName, "Exploded Attribute preserved ColorName");
        Equal(EntityShadowMode.Receive, expText.ShadowMode, "Exploded Attribute preserved ShadowMode");
        Check(expText.ProxyGraphics!.SequenceEqual(new byte[] { 9, 10 }), "Exploded Attribute preserved ProxyGraphics");
        Equal("attr_xd", expText.XData["EXP_APP"].XDataRecord.Single().Value, "Exploded Attribute preserved XData");

        // 5. Layout.Clone null-checks Viewport
        var nullVpLayout = new Layout("Sheet_NoVp");
        typeof(Layout).GetField("viewport", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!.SetValue(nullVpLayout, null);
        var clonedLayout = (Layout)nullVpLayout.Clone("Sheet_NoVp_Copy");
        Check(clonedLayout.Viewport == null, "Layout.Clone handled null Viewport without NRE");

        // 6. MathHelper.Transform empty input returns elevation == 0.0 (not NaN)
        var emptyOcs = MathHelper.Transform(Array.Empty<Vector3>(), Vector3.UnitZ, out double emptyElev);
        Equal(0, emptyOcs.Count, "Empty Transform returned empty list");
        Equal(0.0, emptyElev, "Empty Transform returned 0.0 elevation (not NaN)");

        // 7. DxfCodePageHelper resolves CP437/850/932/936/949/950 aliases cleanly
        foreach (var (name, expectedCp) in new[]
        {
            ("CP437", 437), ("CP850", 850),
            ("CP932", 932), ("CP936", 936), ("CP949", 949), ("CP950", 950)
        })
        {
            var helperType = typeof(DxfDocument).Assembly.GetType("netDxf.IO.DxfCodePageHelper", true)!;
            var method = helperType.GetMethod("TryResolveCodePage", System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static)!;
            object?[] args = { name, 0 };
            bool ok = (bool)method.Invoke(null, args)!;
            Check(ok, $"DxfCodePageHelper failed to resolve '{name}'");
            Equal(expectedCp, (int)args[1]!, $"DxfCodePageHelper resolved '{name}' to wrong code page");
        }
    }

    private static string? FindTestSupportFolder()
    {
        foreach (string? root in new[] { Directory.GetCurrentDirectory(), AppContext.BaseDirectory })
        {
            string? dir = root;
            for (int i = 0; i < 10 && !string.IsNullOrEmpty(dir); i++)
            {
                string candidate = Path.Combine(dir, "TestDxfDocument", "Support");
                if (File.Exists(Path.Combine(candidate, "ltypeshp.shx")))
                {
                    return candidate;
                }
                dir = Directory.GetParent(dir)?.FullName;
            }
        }
        return null;
    }

    private static void AuditRound6LinetypeUprightAndBlockRecordPreviewIcon()
    {
        // 1. LinetypeSegmentRotationType.Upright (flag bit 8 in LTYPE group 74): 10 for text, 12 for shape (ASCII & Binary)
        var shapeStyle = new ShapeStyle("LTYPESHP_R6", ShapeStyle.DefaultShapeFile);
        var lt = new Linetype("UPRIGHT_LT", "Upright text and shape segments");
        lt.Segments.Add(new LinetypeSimpleSegment(1.0));
        lt.Segments.Add(new LinetypeTextSegment("UP", TextStyle.Default, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Upright, 15.0, 0.25));
        lt.Segments.Add(new LinetypeTextSegment("REL", TextStyle.Default, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Relative, 0.0, 0.25));
        lt.Segments.Add(new LinetypeTextSegment("ABS", TextStyle.Default, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Absolute, 30.0, 0.25));
        lt.Segments.Add(new LinetypeShapeSegment("TRACK1", shapeStyle, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Upright, 10.0, 0.5) { ShapeNumber = 130 });
        lt.Segments.Add(new LinetypeShapeSegment("TRACK1", shapeStyle, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Relative, 0.0, 0.5) { ShapeNumber = 130 });
        lt.Segments.Add(new LinetypeShapeSegment("TRACK1", shapeStyle, -0.5, Vector2.Zero, LinetypeSegmentRotationType.Absolute, 20.0, 0.5) { ShapeNumber = 130 });

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Linetypes.Add((Linetype)lt.Clone());
            using var ms = new MemoryStream();
            Check(doc.Save(ms, binary), $"Upright linetype save failed (binary={binary})");
            byte[] saved = ms.ToArray();

            using (var rawMs = new MemoryStream(saved, false))
            {
                var raw = DxfRawDocument.Load(rawMs);
                var ltRec = raw.Sections.Single(s => s.Name == "TABLES").Records
                    .Single(r => r.Name == "LTYPE" && r.Tags.Any(t => t.Code == 2 && Equals(t.Value, "UPRIGHT_LT")));
                var codes74 = ltRec.Tags.Where(t => t.Code == 74).Select(t => Convert.ToInt16(t.Value)).ToList();
                Equal(7, codes74.Count, $"Expected 7 group-74 codes (binary={binary})");
                Equal((short)0, codes74[0], $"Simple segment 74=0 (binary={binary})");
                Equal((short)10, codes74[1], $"Upright text segment 74=10 (binary={binary})");
                Equal((short)2, codes74[2], $"Relative text segment 74=2 (binary={binary})");
                Equal((short)3, codes74[3], $"Absolute text segment 74=3 (binary={binary})");
                Equal((short)12, codes74[4], $"Upright shape segment 74=12 (binary={binary})");
                Equal((short)4, codes74[5], $"Relative shape segment 74=4 (binary={binary})");
                Equal((short)5, codes74[6], $"Absolute shape segment 74=5 (binary={binary})");
            }

            using var loadMs = new MemoryStream(saved, false);
            var loaded = DxfDocument.Load(loadMs) ?? throw new InvalidOperationException("Upright linetype reload failed");
            var reloadedLt = loaded.Linetypes["UPRIGHT_LT"];
            Equal(7, reloadedLt.Segments.Count, $"Reloaded segment count (binary={binary})");
            Equal(LinetypeSegmentRotationType.Upright, ((LinetypeTextSegment)reloadedLt.Segments[1]).RotationType, $"Reloaded Upright text (binary={binary})");
            Equal(LinetypeSegmentRotationType.Relative, ((LinetypeTextSegment)reloadedLt.Segments[2]).RotationType, $"Reloaded Relative text (binary={binary})");
            Equal(LinetypeSegmentRotationType.Absolute, ((LinetypeTextSegment)reloadedLt.Segments[3]).RotationType, $"Reloaded Absolute text (binary={binary})");
            Equal(LinetypeSegmentRotationType.Upright, ((LinetypeShapeSegment)reloadedLt.Segments[4]).RotationType, $"Reloaded Upright shape (binary={binary})");
            Equal(LinetypeSegmentRotationType.Relative, ((LinetypeShapeSegment)reloadedLt.Segments[5]).RotationType, $"Reloaded Relative shape (binary={binary})");
            Equal(LinetypeSegmentRotationType.Absolute, ((LinetypeShapeSegment)reloadedLt.Segments[6]).RotationType, $"Reloaded Absolute shape (binary={binary})");
        }

        // 2. BLOCK_RECORD group 310 preview icon round-trip (>127 bytes multi-chunk, ASCII & Binary) + null omission + Clone + 102 skipping
        byte[] iconBytes = new byte[300];
        for (int i = 0; i < iconBytes.Length; i++) iconBytes[i] = (byte)((i * 37 + 11) & 0xFF);

        var iconBlock = new Block("ICON_BLK");
        iconBlock.Record.PreviewIcon = (byte[])iconBytes.Clone();
        iconBlock.Entities.Add(new Line(Vector2.Zero, new Vector2(10, 0)));

        var clonedIconBlock = (Block)iconBlock.Clone("ICON_BLK_CLONE");
        Check(clonedIconBlock.Record.PreviewIcon != null && clonedIconBlock.Record.PreviewIcon.SequenceEqual(iconBytes), "Block.Clone copied PreviewIcon");
        iconBlock.Record.PreviewIcon[0] ^= 0xFF;
        Check(clonedIconBlock.Record.PreviewIcon![0] == iconBytes[0], "Block.Clone deep-copied PreviewIcon array");
        iconBlock.Record.PreviewIcon[0] ^= 0xFF;

        var plainBlock = new Block("PLAIN_BLK");
        plainBlock.Entities.Add(new Point(Vector3.Zero));

        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Blocks.Add((Block)iconBlock.Clone());
            doc.Blocks.Add((Block)plainBlock.Clone());
            using var ms = new MemoryStream();
            Check(doc.Save(ms, binary), $"PreviewIcon block save failed (binary={binary})");
            byte[] saved = ms.ToArray();

            using (var rawMs = new MemoryStream(saved, false))
            {
                var raw = DxfRawDocument.Load(rawMs);
                var tables = raw.Sections.Single(s => s.Name == "TABLES").Records;
                var iconRec = tables.Single(r => r.Name == "BLOCK_RECORD" && r.Tags.Any(t => t.Code == 2 && Equals(t.Value, "ICON_BLK")));
                var chunkSizes = iconRec.Tags.Where(t => t.Code == 310).Select(t => ((byte[])t.Value).Length).ToList();
                Equal(3, chunkSizes.Count, $"300-byte PreviewIcon split into 3 chunks (binary={binary})");
                Equal(127, chunkSizes[0], $"Chunk 0 length == 127 (binary={binary})");
                Equal(127, chunkSizes[1], $"Chunk 1 length == 127 (binary={binary})");
                Equal(46, chunkSizes[2], $"Chunk 2 length == 46 (binary={binary})");

                var plainRec = tables.Single(r => r.Name == "BLOCK_RECORD" && r.Tags.Any(t => t.Code == 2 && Equals(t.Value, "PLAIN_BLK")));
                Check(!plainRec.Tags.Any(t => t.Code == 310), $"Empty PreviewIcon emits no 310 tags (binary={binary})");
            }

            using var loadMs = new MemoryStream(saved, false);
            var loaded = DxfDocument.Load(loadMs) ?? throw new InvalidOperationException("PreviewIcon block reload failed");
            Check(loaded.Blocks["ICON_BLK"].Record.PreviewIcon != null &&
                  loaded.Blocks["ICON_BLK"].Record.PreviewIcon.SequenceEqual(iconBytes),
                  $"PreviewIcon bytes round-tripped identically (binary={binary})");
            Check(loaded.Blocks["PLAIN_BLK"].Record.PreviewIcon == null, $"Null PreviewIcon stays null (binary={binary})");
        }

        // BLOCK_RECORD with 102 control group containing decoy 2/70/280/281/310/340 tags
        var brTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "A1"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "BLOCK_RECORD"), new(5, "A2"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"),
            new(2, "CTRL_BLK"),
            new(70, (short)DrawingUnits.Millimeters),
            new(280, (short)0),
            new(281, (short)1),
            new(310, new byte[] { 0xAA, 0xBB }),
            new(102, "{CUSTOM_BR_CTRL"),
            new(2, "DECOY_NAME"),
            new(70, (short)DrawingUnits.Inches),
            new(280, (short)1),
            new(281, (short)0),
            new(310, new byte[] { 0x99 }),
            new(340, "DEAD"),
            new(102, "}"),
            new(310, new byte[] { 0xCC, 0xDD }),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "B1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "CTRL_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "B2"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        foreach (bool binary in new[] { false, true })
        {
            using var ms = new MemoryStream(RawFixtureBytes(brTags, binary), false);
            var loaded = DxfDocument.Load(ms) ?? throw new InvalidOperationException("BLOCK_RECORD 102 fixture failed");
            var rec = loaded.Blocks["CTRL_BLK"].Record;
            Equal(DrawingUnits.Millimeters, rec.Units, $"BLOCK_RECORD 102 did not clobber Units (binary={binary})");
            Equal(false, rec.AllowExploding, $"BLOCK_RECORD 102 did not clobber AllowExploding (binary={binary})");
            Equal(true, rec.ScaleUniformly, $"BLOCK_RECORD 102 did not clobber ScaleUniformly (binary={binary})");
            Check(rec.PreviewIcon != null && rec.PreviewIcon.SequenceEqual(new byte[] { 0xAA, 0xBB, 0xCC, 0xDD }),
                $"BLOCK_RECORD 102 skipped decoy 310 and concatenated real 310 chunks (binary={binary})");
        }
    }

    private static void AuditRound6LayoutModelTabOrderAndSubclassIsolation()
    {
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "10"), new(100, "AcDbSymbolTable"), new(70, (short)3),
            new(0, "BLOCK_RECORD"), new(5, "11"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Model_Space"), new(340, "20"),
            new(0, "BLOCK_RECORD"), new(5, "12"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Paper_Space"), new(340, "21"),
            new(0, "BLOCK_RECORD"), new(5, "13"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Paper_Space0"), new(340, "22"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "30"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Model_Space"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "31"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "BLOCK"), new(5, "32"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Paper_Space"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "33"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "BLOCK"), new(5, "34"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Paper_Space0"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "35"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "1"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_LAYOUT"), new(350, "2"),
            new(0, "DICTIONARY"), new(5, "2"), new(330, "1"), new(100, "AcDbDictionary"),
            new(3, "Model"), new(350, "20"),
            new(3, "Layout1"), new(350, "21"),
            new(3, "Layout2"), new(350, "22"),
            // Model layout with TabOrder=0 + trailing private derived subclass 100 + XData
            new(0, "LAYOUT"), new(5, "20"), new(330, "2"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "Model"), new(70, (short)1), new(71, (short)0), new(330, "11"),
            new(100, "AcDbCustomLayoutExt"), new(1, "CLOBBERED_MODEL"), new(70, (short)99), new(71, (short)88), new(330, "FFFF"),
            new(1001, "ROUND6_LAYOUT_APP"), new(1000, "model_xd"),
            // Paper space Layout1 with TabOrder=0 (must get positive default) + trailing private 100
            new(0, "LAYOUT"), new(5, "21"), new(330, "2"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "Layout1"), new(70, (short)2), new(71, (short)0), new(330, "12"),
            new(100, "AcDbCustomLayoutExt"), new(1, "CLOBBERED_L1"), new(70, (short)77), new(71, (short)55), new(330, "EEEE"),
            // Paper space Layout2 with explicit TabOrder=5
            new(0, "LAYOUT"), new(5, "22"), new(330, "2"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "Layout2"), new(70, (short)0), new(71, (short)5), new(330, "13"),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        foreach (bool binary in new[] { false, true })
        {
            using var ms = new MemoryStream(RawFixtureBytes(tags, binary), false);
            var doc = DxfDocument.Load(ms) ?? throw new InvalidOperationException($"Layout fixture failed (binary={binary})");
            Check(doc.Layouts.Contains("Model"), $"Model layout preserved (binary={binary})");
            Check(!doc.Layouts.Contains("CLOBBERED_MODEL"), $"Private 100 did not clobber Model name (binary={binary})");
            var model = doc.Layouts["Model"];
            Equal((short)0, model.TabOrder, $"Model TabOrder == 0 preserved (binary={binary})");
            Equal((short?)1, model.ControlFlags, $"Model ControlFlags not clobbered by private 100 (binary={binary})");
            Equal("model_xd", model.XData["ROUND6_LAYOUT_APP"].XDataRecord.Single().Value, $"Model XData preserved after private 100 (binary={binary})");

            var l1 = doc.Layouts["Layout1"];
            Check(l1.TabOrder > 0 && l1.TabOrder != 55, $"Paper-space Layout1 got positive default TabOrder, not private 55 (binary={binary})");
            Equal((short?)2, l1.ControlFlags, $"Layout1 ControlFlags not clobbered (binary={binary})");
            Equal((short)5, doc.Layouts["Layout2"].TabOrder, $"Layout2 explicit TabOrder == 5 preserved (binary={binary})");

            // Round-trip save/reload preserves Model TabOrder == 0
            using var rtMs = new MemoryStream();
            Check(doc.Save(rtMs, binary), $"Layout round-trip save failed (binary={binary})");
            rtMs.Position = 0;
            var reloaded = DxfDocument.Load(rtMs) ?? throw new InvalidOperationException("Layout round-trip reload failed");
            Equal((short)0, reloaded.Layouts["Model"].TabOrder, $"Round-tripped Model TabOrder == 0 (binary={binary})");
        }
    }

    private static void AuditRound6MLineWireConsistencyAndTransformGuards()
    {
        // Case A: Style gains a 3rd element after MLine construction (Style.Elements.Count == 3, Vertexes[i].Distances.Length == 2)
        var styleGrow = new MLineStyle("GROW_MLS");
        var mlineGrow = new MLine(new[] { new Vector2(0, 0), new Vector2(10, 0) }, styleGrow, 1.0);
        styleGrow.Elements.Add(new MLineStyleElement(0.25));
        Equal(3, styleGrow.Elements.Count, "Style now has 3 elements");
        Equal(2, mlineGrow.Vertexes[0].Distances.Length, "Vertex still has 2 distance slots before Update");

        // TransformBy must not throw IndexOutOfRangeException
        mlineGrow.TransformBy(Matrix3.RotationZ(MathHelper.HalfPI), new Vector3(1, 2, 3));
        Equal(3, mlineGrow.Vertexes[0].Distances.Length, "TransformBy resized newDistances cleanly");

        // Re-create mismatched MLine (3 style elements vs 2 vertex distance slots) and save/reload in ASCII & Binary
        var styleGrow2 = new MLineStyle("GROW_MLS_2");
        var mlineGrow2 = new MLine(new[] { new Vector2(0, 0), new Vector2(10, 0) }, styleGrow2, 1.0);
        styleGrow2.Elements.Add(new MLineStyleElement(0.25));
        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Entities.Add(mlineGrow2);
            using var ms = new MemoryStream();
            Check(doc.Save(ms, binary), $"Mismatched MLine (grow) save failed (binary={binary})");
            byte[] saved = ms.ToArray();
            doc.Entities.Remove(mlineGrow2);

            using (var rawMs = new MemoryStream(saved, false))
            {
                var raw = DxfRawDocument.Load(rawMs);
                var mlineRec = raw.Sections.Single(s => s.Name == "ENTITIES").Records.Single(r => r.Name == "MLINE");
                short g73 = Convert.ToInt16(mlineRec.Tags.Single(t => t.Code == 73).Value);
                int count74 = mlineRec.Tags.Count(t => t.Code == 74);
                int count75 = mlineRec.Tags.Count(t => t.Code == 75);
                Equal((short)3, g73, $"MLINE group 73 == 3 (binary={binary})");
                Equal(6, count74, $"MLINE emitted 2*3 == 6 group-74 blocks matching 73 (binary={binary})");
                Equal(6, count75, $"MLINE emitted 2*3 == 6 group-75 blocks matching 73 (binary={binary})");
            }

            using var loadMs = new MemoryStream(saved, false);
            var reloaded = DxfDocument.Load(loadMs) ?? throw new InvalidOperationException("Mismatched MLine (grow) reload failed");
            var rm = reloaded.Entities.MLines.Single();
            Equal(2, rm.Vertexes.Count, $"Reloaded grow MLine has 2 vertices (binary={binary})");
            Equal(3, rm.Vertexes[0].Distances.Length, $"Reloaded grow MLine vertex has 3 element slots (binary={binary})");
        }

        // Case B: Style shrinks (3 vertex distance slots vs 2 style elements)
        var styleShrink = new MLineStyle("SHRINK_MLS");
        styleShrink.Elements.Add(new MLineStyleElement(0.25));
        var mlineShrink = new MLine(new[] { new Vector2(0, 0), new Vector2(10, 0) }, styleShrink, 1.0);
        styleShrink.Elements.RemoveAt(2);
        Equal(2, styleShrink.Elements.Count, "Style shrunk to 2 elements");
        Equal(3, mlineShrink.Vertexes[0].Distances.Length, "Vertex still has 3 distance slots");
        foreach (bool binary in new[] { false, true })
        {
            var doc = new DxfDocument(DxfVersion.AutoCad2018);
            doc.Entities.Add(mlineShrink);
            using var ms = new MemoryStream();
            Check(doc.Save(ms, binary), $"Mismatched MLine (shrink) save failed (binary={binary})");
            byte[] saved = ms.ToArray();
            doc.Entities.Remove(mlineShrink);

            using var loadMs = new MemoryStream(saved, false);
            var reloaded = DxfDocument.Load(loadMs) ?? throw new InvalidOperationException("Mismatched MLine (shrink) reload failed");
            var rm = reloaded.Entities.MLines.Single();
            Equal(2, rm.Vertexes.Count, $"Reloaded shrink MLine has 2 vertices (binary={binary})");
            Equal(2, rm.Vertexes[0].Distances.Length, $"Reloaded shrink MLine vertex clamped to 2 slots (binary={binary})");
        }

        // Case C: Empty MLine (0 vertices) TransformBy must not throw ArgumentOutOfRangeException
        var emptyMline = new MLine();
        Equal(0, emptyMline.Vertexes.Count, "Empty MLine starts with 0 vertices");
        emptyMline.TransformBy(Matrix3.RotationZ(0.5), new Vector3(1, 2, 3));
        Equal(0, emptyMline.Vertexes.Count, "Empty MLine survived TransformBy cleanly");
    }

    private static void AuditRound6DimensionElevationAndUnattachedBlockNreGuards()
    {
        // 1. ArcLengthDimension.TransformBy preserves oldElevation for textRefPoint and defPoint
        var arcDim = new ArcLengthDimension(new Vector2(2.0, 3.0), 10.0, 0.0, 90.0, 15.0)
        {
            Elevation = 25.0,
            TextPositionManuallySet = true,
            TextReferencePoint = new Vector2(12.0, 13.0)
        };
        Vector2 origDef = arcDim.ArcDefinitionPoint;
        Vector2 origText = arcDim.TextReferencePoint;
        double origElev = arcDim.Elevation;
        Matrix3 rotX = Matrix3.RotationX(MathHelper.HalfPI);
        Vector3 shift = new Vector3(10.0, 20.0, 30.0);

        Matrix3 oldOW = MathHelper.ArbitraryAxis(arcDim.Normal);
        Vector3 expectedNewNormal = rotX * arcDim.Normal;
        Matrix3 newWO = MathHelper.ArbitraryAxis(expectedNewNormal).Transpose();
        Vector3 expectedDefOcs = newWO * (rotX * (oldOW * new Vector3(origDef.X, origDef.Y, origElev)) + shift);
        Vector3 expectedTextOcs = newWO * (rotX * (oldOW * new Vector3(origText.X, origText.Y, origElev)) + shift);

        arcDim.TransformBy(rotX, shift);
        Near(expectedTextOcs.X, arcDim.TextReferencePoint.X, "ArcLengthDimension transformed manual TextReferencePoint.X used oldElevation");
        Near(expectedTextOcs.Y, arcDim.TextReferencePoint.Y, "ArcLengthDimension transformed manual TextReferencePoint.Y used oldElevation");
        double expectedOffset = Vector2.Distance(arcDim.CenterPoint, new Vector2(expectedDefOcs.X, expectedDefOcs.Y));
        Near(expectedOffset, Math.Abs(arcDim.Offset), "ArcLengthDimension transformed defPoint/Offset used oldElevation");

        // 2. LinearDimension.TransformBy uses 0.0 Z for direction vector refAxis (not Elevation)
        var linDim = new LinearDimension(new Vector2(0.0, 0.0), new Vector2(10.0, 0.0), 5.0, 0.0)
        {
            Elevation = 50.0
        };
        linDim.TransformBy(Matrix3.RotationX(MathHelper.HalfPI), Vector3.Zero);
        Near(0.0, linDim.Rotation, "LinearDimension Rotation unaffected by Elevation=50 under out-of-plane rotation");

        var linDimTilted = new LinearDimension(new Vector2(0.0, 0.0), new Vector2(10.0, 0.0), 5.0, 30.0)
        {
            Elevation = 80.0
        };
        linDimTilted.TransformBy(Matrix3.RotationY(MathHelper.HalfPI), new Vector3(5, 6, 7));
        // Under RotationY(+90deg): old normal (0,0,1) -> new normal (1,0,0).
        // ArbitraryAxis(1,0,0) has X_ocs = (0,1,0), Y_ocs = (0,0,1).
        // Old refAxis (cos30, sin30, 0) rotated by RotY(90) -> (0, sin30, -cos30) -> in new OCS: (sin30, -cos30) -> angle = atan2(-cos30, sin30) = -60 -> 300 deg.
        Near(300.0, linDimTilted.Rotation, "LinearDimension Rotation with Elevation=80 matches pure direction transform");

        // 3. Guard unattached-Block .Record.Owner.Owner NREs across MText, Text, Attribute, Polyline2D, Insert
        var detachedBlock = new Block("DETACHED_BLK");
        var detachedMText = new MText("Hello", Vector3.Zero, 2.5);
        var detachedText = new Text("World", Vector3.Zero, 2.5);
        var detachedPoly = new Polyline2D(new[] { new Vector2(0, 0), new Vector2(5, 5), new Vector2(10, 0) })
        {
            SmoothType = PolylineSmoothType.Quadratic
        };
        var innerBlock = new Block("INNER_BLK");
        innerBlock.AttributeDefinitions.Add(new AttributeDefinition("TAG1") { Value = "V1" });
        var detachedInsert = new Insert(innerBlock);

        detachedBlock.Entities.Add(detachedMText);
        detachedBlock.Entities.Add(detachedText);
        detachedBlock.Entities.Add(detachedPoly);
        detachedBlock.Entities.Add(detachedInsert);

        detachedMText.TransformBy(Matrix3.Scale(-1.0, 1.0, 1.0), Vector3.Zero);
        detachedText.TransformBy(Matrix3.Scale(-1.0, 1.0, 1.0), Vector3.Zero);
        detachedInsert.Attributes.AttributeWithTag("TAG1").TransformBy(Matrix3.Scale(-1.0, 1.0, 1.0), Vector3.Zero);
        var explodedPoly = detachedPoly.Explode();
        Check(explodedPoly.Count > 0, "Detached Polyline2D.Explode succeeded without NRE");
        Matrix3 insMat = detachedInsert.GetTransformation();
        Check(!double.IsNaN(insMat.M11), "Detached Insert.GetTransformation succeeded without NRE");

        // Also Insert inside an unattached Block that has a Layout attached (Record.Layout != null, Record.Owner == null)
        var detachedLayoutBlock = new Block("DETACHED_LAYOUT_BLK");
        var detachedLayout = new Layout("DetachedSheet");
        typeof(BlockRecord).GetProperty("Layout")!.SetValue(detachedLayoutBlock.Record, detachedLayout);
        var insertInLayoutBlock = new Insert(innerBlock);
        detachedLayoutBlock.Entities.Add(insertInLayoutBlock);
        Matrix3 layoutInsMat = insertInLayoutBlock.GetTransformation();
        Check(!double.IsNaN(layoutInsMat.M11), "Detached Layout-Block Insert.GetTransformation succeeded without NRE");
    }

    private static void AuditRound6ReaderSubclassIsolationTrueColorAndResilience()
    {
        // 1. Derived-subclass 100 isolation across Tolerance, Point, Face3D, Shape, Solid, Trace, Ray, XLine,
        //    AttributeDefinition, Attribute (plus pre-AcDbEntity 102), Dimension subtypes (incl. AcDbRotatedDimension),
        //    Block (plus 102 and ENDBLK 102/100), plus Vertex 420-before-62, LayerState 92-before-62,
        //    $TDINDWG == TimeSpan.MaxValue.TotalDays, and empty/missing block name 2.
        string supportFolder = FindTestSupportFolder()
            ?? throw new InvalidOperationException("TestDxfDocument/Support/ltypeshp.shx not found relative to current directory or AppContext.BaseDirectory.");
        var tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"),
            new(9, "$ACADVER"), new(1, "AC1032"),
            new(9, "$TDINDWG"), new(40, TimeSpan.MaxValue.TotalDays),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "STYLE"), new(5, "A10"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "STYLE"), new(5, "A11"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbTextStyleTableRecord"),
            new(2, "Standard"), new(70, (short)0), new(40, 0.0), new(41, 1.0), new(50, 0.0), new(71, (short)0), new(42, 2.5), new(3, "txt.shx"),
            new(0, "STYLE"), new(5, "A12"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbTextStyleTableRecord"),
            new(2, ""), new(70, (short)1), new(40, 0.0), new(41, 1.0), new(50, 0.0), new(71, (short)0), new(42, 0.0), new(3, "ltypeshp.shx"),
            new(0, "ENDTAB"),
            new(0, "TABLE"), new(2, "LAYER"), new(5, "A20"), new(102, "{ACAD_XDICTIONARY"), new(360, "F100"), new(102, "}"),
            new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "LAYER"), new(5, "A21"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbLayerTableRecord"),
            new(2, "0"), new(70, (short)0), new(62, (short)7), new(6, "Continuous"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            // Malformed BLOCK with missing group 2 (must be skipped cleanly, not crash!)
            new(0, "BLOCK"), new(5, "B0"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "LINE"), new(5, "B01"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbLine"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "ENDBLK"), new(5, "B02"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            // Valid BLOCK with 102 control group + trailing derived 100 subclass + ATTDEF with derived 100 subclass
            new(0, "BLOCK"), new(5, "B1"),
            new(102, "{CUSTOM_BLK_CTRL"), new(2, "CTRL_CLOBBER"), new(10, 999.0), new(70, (short)4), new(102, "}"),
            new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "ISOLATED_BLK"), new(70, (short)0), new(10, 1.0), new(20, 2.0), new(30, 3.0), new(4, "REAL_DESC"),
            new(100, "AcDbCustomBlockExt"), new(2, "SUB_CLOBBER"), new(4, "BAD_DESC"), new(10, 888.0), new(70, (short)4),
            new(1001, "R6_APP"), new(1000, "blk_xd"),
            new(0, "ATTDEF"), new(5, "B1A"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 1.0), new(20, 2.0), new(30, 0.0), new(40, 2.5), new(1, "DEF_VAL"),
            new(100, "AcDbAttributeDefinition"), new(3, "DEF_PROMPT"), new(2, "DEF_TAG"), new(70, (short)0),
            new(100, "AcDbCustomAttDefExt"), new(1, "BAD_VAL"), new(2, "BAD_TAG"), new(3, "BAD_PROMPT"), new(70, (short)1), new(71, (short)9), new(280, (short)9),
            new(1001, "R6_APP"), new(1000, "attdef_xd"),
            new(0, "ENDBLK"), new(5, "B2"),
            new(102, "{CUSTOM_ENDBLK_CTRL"), new(5, "BAD1"), new(102, "}"),
            new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(100, "AcDbCustomEndBlk"), new(5, "BAD2"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // TOLERANCE with derived 100
            new(0, "TOLERANCE"), new(5, "E1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbFcf"), new(3, "Standard"), new(10, 5.0), new(20, 6.0), new(30, 0.0),
            new(1, @"{\Fgdt;j}%%v{\Fgdt;n}0.05%%vA%%v%%v"), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(100, "AcDbCustomFcf"), new(1, "INVALID_FCF"), new(10, 999.0), new(11, 0.0), new(21, 1.0),
            new(1001, "R6_APP"), new(1000, "tol_xd"),
            // POINT with derived 100
            new(0, "POINT"), new(5, "E2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbPoint"), new(10, 11.0), new(20, 22.0), new(30, 33.0), new(39, 1.5),
            new(100, "AcDbCustomPoint"), new(10, 999.0), new(39, 99.0), new(50, 45.0),
            new(1001, "R6_APP"), new(1000, "pt_xd"),
            // 3DFACE with derived 100
            new(0, "3DFACE"), new(5, "E3"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbFace"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 1.0), new(22, 1.0), new(32, 0.0),
            new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(70, (short)1),
            new(100, "AcDbCustomFace"), new(10, 500.0), new(70, (short)15),
            // SOLID with derived 100
            new(0, "SOLID"), new(5, "E4"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbTrace"),
            new(10, 2.0), new(20, 0.0), new(30, 0.0),
            new(11, 3.0), new(21, 0.0), new(31, 0.0),
            new(12, 2.0), new(22, 1.0), new(32, 0.0),
            new(13, 3.0), new(23, 1.0), new(33, 0.0),
            new(39, 2.0),
            new(100, "AcDbCustomSolid"), new(10, 500.0), new(39, 99.0),
            // TRACE with derived 100
            new(0, "TRACE"), new(5, "E5"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbTrace"),
            new(10, 4.0), new(20, 0.0), new(30, 0.0),
            new(11, 5.0), new(21, 0.0), new(31, 0.0),
            new(12, 4.0), new(22, 1.0), new(32, 0.0),
            new(13, 5.0), new(23, 1.0), new(33, 0.0),
            new(39, 3.0),
            new(100, "AcDbCustomTrace"), new(10, 500.0), new(39, 99.0),
            // RAY with derived 100
            new(0, "RAY"), new(5, "E6"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbRay"), new(10, 1.0), new(20, 2.0), new(30, 3.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(100, "AcDbCustomRay"), new(10, 999.0), new(11, 0.0), new(21, 1.0),
            // XLINE with derived 100
            new(0, "XLINE"), new(5, "E7"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbXline"), new(10, 4.0), new(20, 5.0), new(30, 6.0), new(11, 0.0), new(21, 1.0), new(31, 0.0),
            new(100, "AcDbCustomXline"), new(10, 999.0), new(11, 1.0), new(21, 0.0),
            // INSERT + ATTRIB with pre-AcDbEntity 102 control group (decoy 5 + decoy 100) + trailing derived 100
            new(0, "INSERT"), new(5, "E8"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(2, "ISOLATED_BLK"), new(66, (short)1), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "E8A"),
            new(102, "{ACAD_REACTORS"), new(330, "E8"), new(5, "BAD3"), new(100, "DecoyInside102"), new(102, "}"),
            new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 1.0), new(20, 2.0), new(30, 0.0), new(40, 2.5), new(1, "REAL_ATT_VAL"),
            new(100, "AcDbAttribute"), new(2, "DEF_TAG"), new(70, (short)0),
            new(100, "AcDbCustomAttrib"), new(1, "BAD_ATT_VAL"), new(2, "BAD_ATT_TAG"), new(70, (short)1), new(71, (short)9), new(280, (short)9),
            new(1001, "R6_APP"), new(1000, "attrib_xd"),
            new(0, "SEQEND"), new(5, "E8B"), new(100, "AcDbEntity"), new(8, "0"),
            // LinearDimension: AcDbAlignedDimension + AcDbRotatedDimension (both public!) + trailing private 100
            new(0, "DIMENSION"), new(5, "D1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)32),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDbAlignedDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(100, "AcDbRotatedDimension"), new(50, 35.0),
            new(100, "AcDbCustomDim"), new(50, 175.0), new(13, 999.0), new(14, 999.0),
            // AlignedDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)33),
            new(10, 10.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDbAlignedDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(100, "AcDbCustomDim"), new(13, 999.0), new(14, 999.0),
            // RadialDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D3"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)36),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 5.0), new(21, 0.0), new(31, 0.0),
            new(100, "AcDbRadialDimension"), new(15, 10.0), new(25, 0.0), new(35, 0.0), new(40, 2.0),
            new(100, "AcDbCustomDim"), new(15, 999.0), new(40, 88.0),
            // DiametricDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D4"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)35),
            new(10, -10.0), new(20, 0.0), new(30, 0.0),
            new(11, 0.0), new(21, 0.0), new(31, 0.0),
            new(100, "AcDbDiametricDimension"), new(15, 10.0), new(25, 0.0), new(35, 0.0), new(40, 3.0),
            new(100, "AcDbCustomDim"), new(15, 999.0), new(40, 88.0),
            // Angular3PointDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D5"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)37),
            new(10, 5.0), new(20, 5.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDb3PointAngularDimension"),
            new(13, 10.0), new(23, 0.0), new(33, 0.0),
            new(14, 0.0), new(24, 10.0), new(34, 0.0),
            new(15, 0.0), new(25, 0.0), new(35, 0.0),
            new(100, "AcDbCustomDim"), new(15, 999.0),
            // Angular2LineDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D6"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)34),
            new(10, 0.0), new(20, 10.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDb2LineAngularDimension"),
            new(13, 0.0), new(23, 0.0), new(33, 0.0),
            new(14, 10.0), new(24, 0.0), new(34, 0.0),
            new(15, 0.0), new(25, 0.0), new(35, 0.0),
            new(16, 5.0), new(26, 5.0), new(36, 0.0),
            new(100, "AcDbCustomDim"), new(14, 999.0), new(24, 999.0),
            // OrdinateDimension with trailing private 100
            new(0, "DIMENSION"), new(5, "D7"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)102),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 5.0), new(21, 5.0), new(31, 0.0),
            new(100, "AcDbOrdinateDimension"),
            new(13, 4.0), new(23, 3.0), new(33, 0.0),
            new(14, 4.0), new(24, 8.0), new(34, 0.0),
            new(100, "AcDbCustomDim"), new(13, 999.0), new(14, 999.0),
            // ArcLengthDimension with trailing private 100
            new(0, "ARC_DIMENSION"), new(5, "D8"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)37),
            new(10, 8.0), new(20, 8.0), new(30, 0.0),
            new(11, 8.0), new(21, 8.0), new(31, 0.0),
            new(100, "AcDbArcDimension"),
            new(13, 10.0), new(23, 0.0), new(33, 0.0),
            new(14, 0.0), new(24, 10.0), new(34, 0.0),
            new(15, 0.0), new(25, 0.0), new(35, 0.0),
            new(70, (short)0), new(71, (short)0),
            new(100, "AcDbCustomDim"), new(15, 999.0), new(70, (short)1), new(71, (short)1),
            // Legacy-subclass PolyfaceMesh hitting ReadVertex() directly with TrueColor 420 BEFORE ACI 62 (TrueColor must win!)
            new(0, "POLYLINE"), new(5, "C1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbPolyline"), new(66, (short)1), new(70, (short)64), new(71, (short)3), new(72, (short)1),
            new(0, "VERTEX"), new(5, "C2"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbVertex"), new(100, "AcDbPolyFaceMeshVertex"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(70, (short)192),
            new(0, "VERTEX"), new(5, "C3"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbVertex"), new(100, "AcDbPolyFaceMeshVertex"),
            new(10, 1.0), new(20, 0.0), new(30, 0.0), new(70, (short)192),
            new(0, "VERTEX"), new(5, "C4"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbVertex"), new(100, "AcDbPolyFaceMeshVertex"),
            new(10, 0.0), new(20, 1.0), new(30, 0.0), new(70, (short)192),
            new(0, "VERTEX"), new(5, "C5"), new(100, "AcDbEntity"), new(8, "0"),
            new(420, 0x123456), new(62, (short)1),
            new(100, "AcDbFaceRecord"), new(70, (short)128), new(71, (short)1), new(72, (short)2), new(73, (short)3),
            new(0, "SEQEND"), new(5, "C6"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "SHAPE"), new(5, "E9"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbShape"), new(10, 7.0), new(20, 8.0), new(30, 0.0), new(40, 2.0), new(2, "TRACK1"), new(50, 15.0),
            new(100, "AcDbCustomShape"), new(2, "BAD_SHAPE"), new(10, 999.0), new(40, 99.0), new(50, 90.0),
        };
        tags.AddRange(new DxfTag[]
        {
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "F000"), new(330, "0"), new(100, "AcDbDictionary"),
            new(0, "DICTIONARY"), new(5, "F100"), new(330, "A20"), new(100, "AcDbDictionary"),
            new(3, "ACAD_LAYERSTATES"), new(360, "F101"),
            new(0, "DICTIONARY"), new(5, "F101"), new(330, "F100"), new(100, "AcDbDictionary"),
            new(3, "R6_STATE"), new(350, "F102"),
            // LayerState XRECORD with TrueColor 92 BEFORE ACI 62 (TrueColor must win!)
            new(0, "XRECORD"), new(5, "F102"), new(330, "F101"), new(100, "AcDbXrecord"),
            new(280, (short)1), new(91, 255),
            new(8, "0"), new(90, 0), new(92, 0x445566), new(62, (short)3), new(370, (short)-3), new(6, "Continuous"),
            new(0, "ENDSEC"), new(0, "EOF")
        });

        foreach (bool binary in new[] { false, true })
        {
            using var ms = new MemoryStream(RawFixtureBytes(tags, binary), false);
            var support = new[] { supportFolder };
            var doc = DxfDocument.Load(ms, support) ?? throw new InvalidOperationException($"Round-6 resilience fixture failed (binary={binary})");

            Equal(TimeSpan.Zero, doc.DrawingVariables.TdinDwg, $"$TDINDWG == TimeSpan.MaxValue.TotalDays clamped to Zero (binary={binary})");

            Check(doc.Blocks.Contains("ISOLATED_BLK"), $"Valid block loaded after empty-name block (binary={binary})");
            var blk = doc.Blocks["ISOLATED_BLK"];
            Equal(new Vector3(1, 2, 3), blk.Origin, $"Block Origin not clobbered by 102 or derived 100 (binary={binary})");
            Equal("REAL_DESC", blk.Description, $"Block Description not clobbered (binary={binary})");
            Equal("blk_xd", blk.XData["R6_APP"].XDataRecord.Single().Value, $"Block XData preserved (binary={binary})");
            var attDef = blk.AttributeDefinitions["DEF_TAG"];
            Equal("DEF_VAL", attDef.Value, $"ATTDEF Value not clobbered by derived 100 (binary={binary})");
            Equal("DEF_PROMPT", attDef.Prompt, $"ATTDEF Prompt not clobbered (binary={binary})");
            Equal("attdef_xd", attDef.XData["R6_APP"].XDataRecord.Single().Value, $"ATTDEF XData preserved (binary={binary})");

            var tol = doc.Entities.Tolerances.Single();
            Equal(new Vector3(5, 6, 0), tol.Position, $"Tolerance Position not clobbered (binary={binary})");
            Equal("tol_xd", tol.XData["R6_APP"].XDataRecord.Single().Value, $"Tolerance XData preserved (binary={binary})");

            var pt = doc.Entities.Points.Single();
            Equal(new Vector3(11, 22, 33), pt.Position, $"Point Position not clobbered (binary={binary})");
            Near(1.5, pt.Thickness, $"Point Thickness not clobbered (binary={binary})");
            Equal("pt_xd", pt.XData["R6_APP"].XDataRecord.Single().Value, $"Point XData preserved (binary={binary})");

            var face = doc.Entities.Faces3D.Single();
            Equal(Vector3.Zero, face.FirstVertex, $"Face3D FirstVertex not clobbered (binary={binary})");
            Equal(Face3DEdgeFlags.First, face.EdgeFlags, $"Face3D EdgeFlags not clobbered (binary={binary})");

            var solid = doc.Entities.Solids.Single();
            Equal(new Vector2(2, 0), solid.FirstVertex, $"Solid FirstVertex not clobbered (binary={binary})");
            Near(2.0, solid.Thickness, $"Solid Thickness not clobbered (binary={binary})");

            var trace = doc.Entities.Traces.Single();
            Equal(new Vector2(4, 0), trace.FirstVertex, $"Trace FirstVertex not clobbered (binary={binary})");
            Near(3.0, trace.Thickness, $"Trace Thickness not clobbered (binary={binary})");

            var ray = doc.Entities.Rays.Single();
            Equal(new Vector3(1, 2, 3), ray.Origin, $"Ray Origin not clobbered (binary={binary})");
            Equal(Vector3.UnitX, ray.Direction, $"Ray Direction not clobbered (binary={binary})");

            var xline = doc.Entities.XLines.Single();
            Equal(new Vector3(4, 5, 6), xline.Origin, $"XLine Origin not clobbered (binary={binary})");
            Equal(Vector3.UnitY, xline.Direction, $"XLine Direction not clobbered (binary={binary})");

            var attrib = doc.Entities.Inserts.Single().Attributes.Single();
            Equal("DEF_TAG", attrib.Tag, $"ATTRIB Tag not clobbered (binary={binary})");
            Equal("REAL_ATT_VAL", attrib.Value, $"ATTRIB Value not clobbered (binary={binary})");
            Equal("attrib_xd", attrib.XData["R6_APP"].XDataRecord.Single().Value, $"ATTRIB XData preserved (binary={binary})");

            var linDim = doc.Entities.Dimensions.OfType<LinearDimension>().Single();
            Near(35.0, linDim.Rotation, $"LinearDimension kept AcDbRotatedDimension 50=35 and ignored private 50=175 (binary={binary})");
            Equal(Vector2.Zero, linDim.FirstReferencePoint, $"LinearDimension FirstReferencePoint not clobbered (binary={binary})");

            var alignedDim = doc.Entities.Dimensions.OfType<AlignedDimension>().Single();
            Equal(Vector2.Zero, alignedDim.FirstReferencePoint, $"AlignedDimension FirstReferencePoint not clobbered (binary={binary})");

            var radialDim = doc.Entities.Dimensions.OfType<RadialDimension>().Single();
            Near(2.0, radialDim.LeaderLength, $"RadialDimension LeaderLength not clobbered (binary={binary})");

            var diamDim = doc.Entities.Dimensions.OfType<DiametricDimension>().Single();
            Near(3.0, diamDim.LeaderLength, $"DiametricDimension LeaderLength not clobbered (binary={binary})");

            var ang3Dim = doc.Entities.Dimensions.OfType<Angular3PointDimension>().Single();
            Equal(Vector2.Zero, ang3Dim.CenterPoint, $"Angular3PointDimension CenterPoint not clobbered (binary={binary})");

            var ang2Dim = doc.Entities.Dimensions.OfType<Angular2LineDimension>().Single();
            Equal(new Vector2(10, 0), ang2Dim.EndFirstLine, $"Angular2LineDimension EndFirstLine not clobbered (binary={binary})");

            var ordDim = doc.Entities.Dimensions.OfType<OrdinateDimension>().Single();
            Equal(new Vector2(4, 3), ordDim.FeaturePoint, $"OrdinateDimension FeaturePoint not clobbered (binary={binary})");

            var arcLenDim = doc.Entities.Dimensions.OfType<ArcLengthDimension>().Single();
            Equal(Vector2.Zero, arcLenDim.CenterPoint, $"ArcLengthDimension CenterPoint not clobbered (binary={binary})");
            Equal(false, arcLenDim.IsPartial, $"ArcLengthDimension IsPartial not clobbered (binary={binary})");
            Equal(false, arcLenDim.HasLeader, $"ArcLengthDimension HasLeader not clobbered (binary={binary})");

            var pfmFace = doc.Entities.PolyfaceMeshes.Single().Faces.Single();
            Check(pfmFace.Color != null && pfmFace.Color.UseTrueColor && (AciColor.ToTrueColor(pfmFace.Color) & 0xFFFFFF) == 0x123456,
                $"Vertex TrueColor 420 not overwritten by later ACI 62 (binary={binary})");

            var lsProps = doc.Layers.StateManager["R6_STATE"].Properties["0"];
            Check(lsProps.Color.UseTrueColor && (AciColor.ToTrueColor(lsProps.Color) & 0xFFFFFF) == 0x445566,
                $"LayerState TrueColor 92 not overwritten by later ACI 62 (binary={binary})");

            var shape = doc.Entities.Shapes.Single();
            Equal("TRACK1", shape.Name, $"Shape Name not clobbered by derived 100 (binary={binary})");
            Equal(new Vector3(7, 8, 0), shape.Position, $"Shape Position not clobbered (binary={binary})");
            Near(2.0, shape.Size, $"Shape Size not clobbered (binary={binary})");
            Near(15.0, shape.Rotation, $"Shape Rotation not clobbered (binary={binary})");
        }

        // 2. Missing tag 2 in ATTDEF throws FormatException (not ArgumentNullException)
        var badAttDefTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "B1"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "BAD_ATTDEF_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTDEF"), new(5, "B2"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "VAL"),
            new(100, "AcDbAttributeDefinition"), new(3, "PROMPT_ONLY"), new(70, (short)0),
            new(0, "ENDBLK"), new(5, "B3"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        var readerType = typeof(DxfDocument).Assembly.GetType("netDxf.IO.DxfReader", true)!;
        var supportFoldersType = typeof(DxfDocument).Assembly.GetType("netDxf.Collections.SupportFolders", true)!;
        var readMethod = readerType.GetMethod("Read", System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)!;
        foreach (bool binary in new[] { false, true })
        {
            bool caughtFormat = false;
            try
            {
                using var ms = new MemoryStream(RawFixtureBytes(badAttDefTags, binary), false);
                object reader = Activator.CreateInstance(readerType)!;
                object folders = Activator.CreateInstance(supportFoldersType)!;
                readMethod.Invoke(reader, new object[] { ms, folders });
            }
            catch (System.Reflection.TargetInvocationException tie) when (tie.InnerException is FormatException)
            {
                caughtFormat = true;
            }
            Check(caughtFormat, $"Missing tag 2 in ATTDEF threw FormatException (binary={binary})");
        }
    }

    private static void AuditRound7ReviewFixes()
    {
        // 1. TextCodeValueWriter with default rejectNonFiniteDoubles=false must not append ".0" to NaN/Infinity.
        var textWriterType = typeof(DxfDocument).Assembly.GetType("netDxf.IO.TextCodeValueWriter", true)!;
        var writeDoubleMethod = textWriterType.GetMethod("WriteDouble", System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)!;
        using (var sw = new StringWriter())
        {
            object codeWriter = Activator.CreateInstance(textWriterType, sw)!;
            writeDoubleMethod.Invoke(codeWriter, new object[] { double.NaN });
            writeDoubleMethod.Invoke(codeWriter, new object[] { double.PositiveInfinity });
            writeDoubleMethod.Invoke(codeWriter, new object[] { double.NegativeInfinity });
            writeDoubleMethod.Invoke(codeWriter, new object[] { 42.0 });
            string[] lines = sw.ToString().Split(new[] { "\r\n", "\n" }, StringSplitOptions.RemoveEmptyEntries);
            Equal(4, lines.Length, "TextCodeValueWriter emitted 4 lines");
            Equal("NaN", lines[0], "TextCodeValueWriter emits NaN without .0");
            Equal("Infinity", lines[1], "TextCodeValueWriter emits Infinity without .0");
            Equal("-Infinity", lines[2], "TextCodeValueWriter emits -Infinity without .0");
            Equal("42.0", lines[3], "TextCodeValueWriter appends .0 to integer finite double");
        }

        // 2. MathHelper.Epsilon = 100.0 must not break Image, Ray, XLine, Spline, Wipeout, Leader,
        //    ArcLengthDimension, Text, AttributeDefinition, Attribute, or Dimension readers/writers/transforms.
        var epsTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "B10"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockBegin"), new(2, "EPS_BLK"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTDEF"), new(5, "B11"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(39, 1.5),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "DV"),
            new(41, 1.75), new(72, (short)3), new(11, -10.0), new(21, 10.0), new(31, 0.0),
            new(100, "AcDbAttributeDefinition"), new(3, "DP"), new(2, "ETAG"), new(70, (short)0),
            new(0, "ENDBLK"), new(5, "B12"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            // IMAGE 1: non-closed 4-vertex polygonal boundary (first/last distance 5 < 100 must NOT strip vertex 3)
            new(0, "IMAGE"), new(5, "E10"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRasterImage"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 0.0), new(22, 1.0), new(32, 0.0),
            new(13, 10.0), new(23, 10.0), new(340, "1D1"),
            new(70, (short)7), new(280, (short)1), new(281, (short)50), new(282, (short)50), new(283, (short)0),
            new(71, (short)2), new(91, 4),
            new(14, 0.0), new(24, 0.0), new(14, 5.0), new(24, 0.0), new(14, 5.0), new(24, 5.0), new(14, 0.0), new(24, 5.0),
            // IMAGE 2: closed 5-vertex polygonal boundary (last == first must be stripped to 4 vertices)
            new(0, "IMAGE"), new(5, "E11"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRasterImage"),
            new(10, 20.0), new(20, 0.0), new(30, 0.0),
            new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(12, 0.0), new(22, 1.0), new(32, 0.0),
            new(13, 10.0), new(23, 10.0), new(340, "1D1"),
            new(70, (short)7), new(280, (short)1), new(281, (short)50), new(282, (short)50), new(283, (short)0),
            new(71, (short)2), new(91, 5),
            new(14, 0.0), new(24, 0.0), new(14, 5.0), new(24, 0.0), new(14, 5.0), new(24, 5.0), new(14, 0.0), new(24, 5.0), new(14, 0.0), new(24, 0.0),
            // RAY & XLINE with unit directions
            new(0, "RAY"), new(5, "E12"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbRay"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 1.0), new(21, 0.0), new(31, 0.0),
            new(0, "XLINE"), new(5, "E13"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbXline"),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(11, 0.0), new(21, 1.0), new(31, 0.0),
            // Planar SPLINE with non-Z normal (0, 1, 0)
            new(0, "SPLINE"), new(5, "E14"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbSpline"),
            new(210, 0.0), new(220, 1.0), new(230, 0.0),
            new(70, (short)8), new(71, (short)3), new(72, (short)8), new(73, (short)4), new(74, (short)0),
            new(40, 0.0), new(40, 0.0), new(40, 0.0), new(40, 0.0), new(40, 1.0), new(40, 1.0), new(40, 1.0), new(40, 1.0),
            new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(10, 1.0), new(20, 0.0), new(30, 1.0),
            new(10, 2.0), new(20, 0.0), new(30, 0.0),
            new(10, 3.0), new(20, 0.0), new(30, 1.0),
            // ARC_DIMENSION with radius 10 (< 100) and non-zero parameters 41/42
            new(0, "ARC_DIMENSION"), new(5, "E15"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbDimension"), new(3, "Standard"), new(70, (short)37),
            new(10, 8.0), new(20, 8.0), new(30, 0.0), new(11, 8.0), new(21, 8.0), new(31, 0.0),
            new(100, "AcDbArcDimension"),
            new(13, 10.0), new(23, 0.0), new(33, 0.0),
            new(14, 0.0), new(24, 10.0), new(34, 0.0),
            new(15, 0.0), new(25, 0.0), new(35, 0.0),
            new(41, 0.25), new(42, 1.25),
            // Aligned TEXT with omitted rotation and non-zero thickness
            new(0, "TEXT"), new(5, "E16"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbText"),
            new(39, 2.0), new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "ALN"),
            new(72, (short)3), new(11, -10.0), new(21, 10.0), new(31, 0.0),
            // INSERT + Aligned ATTRIB with omitted rotation, widthFactor 1.75, thickness 1.5
            new(0, "INSERT"), new(5, "E17"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbBlockReference"), new(2, "EPS_BLK"), new(66, (short)1), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ATTRIB"), new(5, "E18"), new(100, "AcDbEntity"), new(8, "0"),
            new(100, "AcDbText"), new(39, 1.5),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(40, 2.5), new(1, "AV"),
            new(41, 1.75), new(72, (short)3), new(11, -10.0), new(21, 10.0), new(31, 0.0),
            new(100, "AcDbAttribute"), new(2, "ETAG"), new(70, (short)0),
            new(0, "SEQEND"), new(5, "E19"), new(100, "AcDbEntity"), new(8, "0"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "1"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_IMAGE_DICT"), new(350, "2"),
            new(0, "DICTIONARY"), new(5, "2"), new(330, "1"), new(100, "AcDbDictionary"),
            new(3, "EPS_IMG"), new(350, "1D1"),
            new(0, "IMAGEDEF"), new(5, "1D1"), new(330, "2"), new(100, "AcDbRasterImageDef"),
            new(1, "eps.png"), new(10, 100.0), new(20, 100.0), new(11, 1.0), new(21, 1.0), new(280, (short)1), new(281, (short)0),
            new(0, "ENDSEC"), new(0, "EOF")
        };

        var writeDoc = new DxfDocument(DxfVersion.AutoCad2018);
        writeDoc.Entities.Add(new Wipeout(0, 0, 10, 10));
        writeDoc.Entities.Add(new LinearDimension(Vector2.Zero, new Vector2(10, 0), 5.0, 0.0)
        {
            HorizontalDirection = 15.0,
            ObliqueAngle = 20.0
        });
        writeDoc.Entities.Add(new AlignedDimension(Vector2.Zero, new Vector2(10, 0), 5.0)
        {
            ObliqueAngle = 25.0
        });
        var prebuiltLeader = new Leader(new[] { new Vector2(0.0, 0.0), new Vector2(10.0, 0.0) });

        double savedEpsilon = MathHelper.Epsilon;
        try
        {
            MathHelper.Epsilon = 100.0;

            using var loadStream = new MemoryStream(RawFixtureBytes(epsTags, false), false);
            var epsDoc = DxfDocument.Load(loadStream) ?? throw new InvalidOperationException("Epsilon=100 load failed");

            var imgs = epsDoc.Entities.Images.OrderBy(im => im.Position.X).ToList();
            Equal(2, imgs.Count, "Both IMAGE entities loaded under Epsilon=100");
            Equal(4, imgs[0].ClippingBoundary.Vertexes.Count, "Non-closed polygonal boundary kept all 4 vertices under Epsilon=100");
            Equal(4, imgs[1].ClippingBoundary.Vertexes.Count, "Closed polygonal boundary stripped closing vertex to 4 under Epsilon=100");

            Equal(1, epsDoc.Entities.Rays.Count(), "RAY loaded under Epsilon=100");
            Equal(1, epsDoc.Entities.XLines.Count(), "XLINE loaded under Epsilon=100");

            var spline = epsDoc.Entities.Splines.Single();
            Near(0.0, spline.Normal.X, "SPLINE Normal.X under Epsilon=100");
            Near(1.0, spline.Normal.Y, "SPLINE Normal.Y under Epsilon=100");
            Near(0.0, spline.Normal.Z, "SPLINE Normal.Z under Epsilon=100");

            var arcDim = epsDoc.Entities.Dimensions.OfType<ArcLengthDimension>().Single();
            Near(10.0, arcDim.Radius, "ARC_DIMENSION loaded with radius 10 under Epsilon=100");

            var txt = epsDoc.Entities.Texts.Single();
            Near(135.0, txt.Rotation, "Aligned TEXT computed rotation 135 under Epsilon=100");

            var attDef = epsDoc.Blocks["EPS_BLK"].AttributeDefinitions["ETAG"];
            Near(135.0, attDef.Rotation, "Aligned ATTDEF computed rotation 135 under Epsilon=100");
            Near(1.75, attDef.WidthFactor, "ATTDEF preserved WidthFactor 1.75 under Epsilon=100");

            var att = epsDoc.Entities.Inserts.Single().Attributes.Single();
            Near(135.0, att.Rotation, "Aligned ATTRIB computed rotation 135 under Epsilon=100");
            Near(1.75, att.WidthFactor, "ATTRIB preserved WidthFactor 1.75 under Epsilon=100");

            using var saveStream = new MemoryStream();
            Check(epsDoc.Save(saveStream, false), "Save of loaded doc under Epsilon=100 succeeded");
            saveStream.Position = 0;
            var raw = DxfRawDocument.Load(saveStream);
            var entRecs = raw.Sections.Single(s => s.Name == "ENTITIES").Records;
            var blkRecs = raw.Sections.Single(s => s.Name == "BLOCKS").Records;

            var splineRec = entRecs.Single(r => r.Name == "SPLINE");
            Check(splineRec.Tags.Any(t => t.Code == 220 && Math.Abs(Convert.ToDouble(t.Value) - 1.0) < 1e-9), "SPLINE emitted non-Z normal 220 under Epsilon=100");

            var arcDimRec = entRecs.Single(r => r.Name == "ARC_DIMENSION");
            Check(arcDimRec.Tags.Any(t => t.Code == 41 && Math.Abs(Convert.ToDouble(t.Value) - 0.25) < 1e-9), "ARC_DIMENSION emitted group 41 under Epsilon=100");
            Check(arcDimRec.Tags.Any(t => t.Code == 42 && Math.Abs(Convert.ToDouble(t.Value) - 1.25) < 1e-9), "ARC_DIMENSION emitted group 42 under Epsilon=100");

            var textRec = entRecs.Single(r => r.Name == "TEXT");
            Check(textRec.Tags.Any(t => t.Code == 39 && Math.Abs(Convert.ToDouble(t.Value) - 2.0) < 1e-9), "TEXT emitted group 39 thickness under Epsilon=100");

            var attDefRec = blkRecs.Single(r => r.Name == "ATTDEF");
            Check(attDefRec.Tags.Any(t => t.Code == 39 && Math.Abs(Convert.ToDouble(t.Value) - 1.5) < 1e-9), "ATTDEF emitted group 39 thickness under Epsilon=100");

            var attribRec = entRecs.Single(r => r.Name == "ATTRIB");
            Check(attribRec.Tags.Any(t => t.Code == 39 && Math.Abs(Convert.ToDouble(t.Value) - 1.5) < 1e-9), "ATTRIB emitted group 39 thickness under Epsilon=100");

            using var writeStream = new MemoryStream();
            Check(writeDoc.Save(writeStream, false), "Save of prebuilt doc under Epsilon=100 succeeded");
            writeStream.Position = 0;
            var writeRaw = DxfRawDocument.Load(writeStream);
            var writeEntRecs = writeRaw.Sections.Single(s => s.Name == "ENTITIES").Records;

            var wipeoutRec = writeEntRecs.Single(r => r.Name == "WIPEOUT");
            Near(10.0, Convert.ToDouble(wipeoutRec.Tags.Single(t => t.Code == 11).Value), "WIPEOUT U-axis not clamped to 1.0 under Epsilon=100");

            var dimRecs = writeEntRecs.Where(r => r.Name == "DIMENSION").ToList();
            Check(dimRecs.Any(r => r.Tags.Any(t => t.Code == 51 && Math.Abs(Convert.ToDouble(t.Value) - 15.0) < 1e-9)), "DIMENSION emitted group 51 under Epsilon=100");
            Check(dimRecs.Any(r => r.Tags.Any(t => t.Code == 52 && Math.Abs(Convert.ToDouble(t.Value) - 20.0) < 1e-9)), "LinearDimension emitted group 52 under Epsilon=100");
            Check(dimRecs.Any(r => r.Tags.Any(t => t.Code == 52 && Math.Abs(Convert.ToDouble(t.Value) - 25.0) < 1e-9)), "AlignedDimension emitted group 52 under Epsilon=100");

            prebuiltLeader.TransformBy(Matrix3.RotationZ(MathHelper.HalfPI), Vector3.Zero);
            Near(0.0, prebuiltLeader.Direction.X, "Leader.TransformBy rotated Direction.X under Epsilon=100");
            Near(1.0, prebuiltLeader.Direction.Y, "Leader.TransformBy rotated Direction.Y under Epsilon=100");
        }
        finally
        {
            MathHelper.Epsilon = savedEpsilon;
        }

        // 3. Model layout omitting group 71 stays TabOrder == 0, and Layout.Clone preserves TabOrder invariants.
        var modelOmit71Tags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "10"), new(100, "AcDbSymbolTable"), new(70, (short)2),
            new(0, "BLOCK_RECORD"), new(5, "11"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Model_Space"), new(340, "20"),
            new(0, "BLOCK_RECORD"), new(5, "12"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Paper_Space"), new(340, "21"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "30"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Model_Space"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "31"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "BLOCK"), new(5, "32"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Paper_Space"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "33"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            new(0, "DICTIONARY"), new(5, "1"), new(330, "0"), new(100, "AcDbDictionary"),
            new(3, "ACAD_LAYOUT"), new(350, "2"),
            new(0, "DICTIONARY"), new(5, "2"), new(330, "1"), new(100, "AcDbDictionary"),
            new(3, "Model"), new(350, "20"),
            new(3, "SheetA"), new(350, "21"),
            // Model layout omits group 71 completely
            new(0, "LAYOUT"), new(5, "20"), new(330, "2"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "Model"), new(70, (short)1), new(330, "11"),
            // Paper space layout omits group 71 completely (must receive positive tab order)
            new(0, "LAYOUT"), new(5, "21"), new(330, "2"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "SheetA"), new(70, (short)0), new(330, "12"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using (var ms = new MemoryStream(RawFixtureBytes(modelOmit71Tags, false), false))
        {
            var layoutDoc = DxfDocument.Load(ms) ?? throw new InvalidOperationException("Omitted-71 layout fixture failed");
            Equal((short)0, layoutDoc.Layouts["Model"].TabOrder, "Model layout omitting group 71 keeps TabOrder == 0");
            Check(layoutDoc.Layouts["SheetA"].TabOrder > 0, "PaperSpace layout omitting group 71 gets positive TabOrder");
        }
        var freshLayout = new Layout("FreshSheet");
        var clonedFresh = (Layout)freshLayout.Clone("ClonedFreshSheet");
        Equal((short)1, clonedFresh.TabOrder, "Layout.Clone of unattached paper-space layout gets TabOrder == 1");
        freshLayout.TabOrder = 4;
        var clonedOrdered = (Layout)freshLayout.Clone("ClonedOrderedSheet");
        Equal((short)4, clonedOrdered.TabOrder, "Layout.Clone preserves explicit positive TabOrder");

        // 4. ReadObjects fallback dictionary path calls UpdateObjectCollectionHandles when Layouts was eagerly created.
        var fallbackDictTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "TABLES"),
            new(0, "TABLE"), new(2, "BLOCK_RECORD"), new(5, "1"), new(100, "AcDbSymbolTable"), new(70, (short)1),
            new(0, "BLOCK_RECORD"), new(5, "11"), new(100, "AcDbSymbolTableRecord"), new(100, "AcDbBlockTableRecord"), new(2, "*Model_Space"),
            new(0, "ENDTAB"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "BLOCKS"),
            new(0, "BLOCK"), new(5, "12"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockBegin"), new(2, "*Model_Space"), new(70, (short)0), new(10, 0.0), new(20, 0.0), new(30, 0.0),
            new(0, "ENDBLK"), new(5, "13"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbBlockEnd"),
            new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "OBJECTS"),
            // MLINESTYLE and Model LAYOUT before any DICTIONARY force eager CreateObjectCollection
            new(0, "MLINESTYLE"), new(5, "50"), new(100, "AcDbMlineStyle"), new(2, "EARLY_MLS"),
            new(70, (short)0), new(62, (short)256), new(51, 90.0), new(52, 90.0), new(71, (short)2),
            new(49, 0.5), new(62, (short)256), new(6, "BYLAYER"),
            new(49, -0.5), new(62, (short)256), new(6, "BYLAYER"),
            new(0, "LAYOUT"), new(5, "60"), new(330, "CAFE"),
            new(100, "AcDbPlotSettings"), new(1, ""), new(2, "none_device"), new(4, "ISO_A4"),
            new(100, "AcDbLayout"), new(1, "Model"), new(70, (short)1), new(71, (short)0), new(330, "11"),
            // First DICTIONARY has non-zero owner 330="999" -> triggers post-loop fallback dictionary path
            new(0, "DICTIONARY"), new(5, "100"), new(330, "999"), new(100, "AcDbDictionary"),
            new(3, "ACAD_LAYOUT"), new(350, "CAFE"),
            new(3, "ACAD_GROUP"), new(350, "BEEF"),
            new(3, "ACAD_MLINESTYLE"), new(350, "C0DE"),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using (var ms = new MemoryStream(RawFixtureBytes(fallbackDictTags, false), false))
        {
            var fbDoc = DxfDocument.Load(ms) ?? throw new InvalidOperationException("Fallback dictionary fixture failed");
            Equal("CAFE", fbDoc.Layouts.Handle, "Fallback dictionary updated eagerly-created Layouts handle");
            Equal("BEEF", fbDoc.Groups.Handle, "Fallback dictionary updated eagerly-created Groups handle");
            Equal("C0DE", fbDoc.MlineStyles.Handle, "Fallback dictionary updated eagerly-created MlineStyles handle");
        }

        // 5. DxfR12Codec rejects non-empty BlockRecord.PreviewIcon.
        var previewBlock = new Block("R12_PREVIEW_BLK");
        previewBlock.Record.PreviewIcon = new byte[] { 0x01, 0x02, 0x03 };
        Throws<NotSupportedException>(() => DxfR12Codec.Create(new EntityObject[] { new Insert(previewBlock) }));

        // 6. MLineVertex.Clone handles null slot in Distances, and MLine.TransformBy resizes AreaFillParameters to Style.Elements.Count.
        var mlineTags = new List<DxfTag>
        {
            new(0, "SECTION"), new(2, "HEADER"), new(9, "$ACADVER"), new(1, "AC1032"), new(0, "ENDSEC"),
            new(0, "SECTION"), new(2, "ENTITIES"),
            new(0, "MLINE"), new(5, "F1"), new(100, "AcDbEntity"), new(8, "0"), new(100, "AcDbMline"),
            new(2, "Standard"), new(40, 1.0), new(70, (short)0), new(71, (short)1), new(72, (short)2), new(73, (short)2),
            new(10, 0.0), new(20, 0.0), new(30, 0.0), new(210, 0.0), new(220, 0.0), new(230, 1.0),
            new(11, 0.0), new(21, 0.0), new(31, 0.0), new(12, 1.0), new(22, 0.0), new(32, 0.0), new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)2), new(41, 0.5), new(41, 0.0), new(75, (short)1), new(42, 0.5),
            new(74, (short)2), new(41, -0.5), new(41, 0.0), new(75, (short)0),
            new(11, 10.0), new(21, 0.0), new(31, 0.0), new(12, 1.0), new(22, 0.0), new(32, 0.0), new(13, 0.0), new(23, 1.0), new(33, 0.0),
            new(74, (short)2), new(41, 0.5), new(41, 0.0), new(75, (short)1), new(42, 0.25),
            new(74, (short)2), new(41, -0.5), new(41, 0.0), new(75, (short)0),
            new(0, "ENDSEC"), new(0, "EOF")
        };
        using (var ms = new MemoryStream(RawFixtureBytes(mlineTags, false), false))
        {
            var mDoc = DxfDocument.Load(ms) ?? throw new InvalidOperationException("MLine fill fixture failed");
            var mline = mDoc.Entities.MLines.Single();
            // Grow style elements (2 -> 3) then TransformBy
            mline.Style.Elements.Add(new MLineStyleElement(0.25));
            mline.TransformBy(Matrix3.Scale(2.0), Vector3.Zero);
            Equal(3, mline.Vertexes[0].AreaFillParameters.Length, "MLine.TransformBy grew AreaFillParameters to match Style.Elements.Count");
            Near(1.0, mline.Vertexes[0].AreaFillParameters[0][0], "MLine.TransformBy scaled existing AreaFillParameters");
            Equal(0, mline.Vertexes[0].AreaFillParameters[2].Count, "MLine.TransformBy initialized added AreaFillParameters slot");

            // Shrink style elements (3 -> 2) then TransformBy
            mline.Style.Elements.RemoveAt(2);
            mline.TransformBy(Matrix3.Scale(1.0), Vector3.Zero);
            Equal(2, mline.Vertexes[0].AreaFillParameters.Length, "MLine.TransformBy shrank AreaFillParameters to match Style.Elements.Count");

            // Null slot in Distances must not throw during MLineVertex.Clone
            mline.Vertexes[0].Distances[0] = null!;
            var clonedVertex = (MLineVertex)mline.Vertexes[0].Clone();
            Check(clonedVertex.Distances[0] != null && clonedVertex.Distances[0].Count == 0, "MLineVertex.Clone tolerated null Distances slot");
        }

        // 7. Viewport.Brightness and Viewport.Contrast reject NaN and Infinity.
        var vp = new Viewport();
        foreach (double bad in new[] { double.NaN, double.PositiveInfinity, double.NegativeInfinity })
        {
            Throws<ArgumentOutOfRangeException>(() => vp.Brightness = bad);
            Throws<ArgumentOutOfRangeException>(() => vp.Contrast = bad);
        }
        vp.Brightness = null;
        vp.Contrast = null;
        vp.Brightness = 50.0;
        vp.Contrast = 75.0;
        Equal(50.0, vp.Brightness!.Value, "Viewport.Brightness accepted finite value");
        Equal(75.0, vp.Contrast!.Value, "Viewport.Contrast accepted finite value");

        // 8. $TDINDWG at and just below TimeSpan.MaxValue.TotalDays falls back to TimeSpan.Zero cleanly.
        double nearMaxDays = BitConverter.Int64BitsToDouble(BitConverter.DoubleToInt64Bits(TimeSpan.MaxValue.TotalDays) - 1);
        foreach (double tdVal in new[] { TimeSpan.MaxValue.TotalDays, nearMaxDays })
        {
            var tdTags = new List<DxfTag>
            {
                new(0, "SECTION"), new(2, "HEADER"),
                new(9, "$ACADVER"), new(1, "AC1032"),
                new(9, "$TDINDWG"), new(40, tdVal),
                new(0, "ENDSEC"), new(0, "EOF")
            };
            using var ms = new MemoryStream(RawFixtureBytes(tdTags, false), false);
            var tdDoc = DxfDocument.Load(ms) ?? throw new InvalidOperationException("$TDINDWG edge fixture failed");
            Check(tdDoc.DrawingVariables.TdinDwg >= TimeSpan.Zero, "$TDINDWG upper-bound value loaded without overflow");
        }
    }
}
