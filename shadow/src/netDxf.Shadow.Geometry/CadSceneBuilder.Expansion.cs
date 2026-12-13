using System.Collections.Immutable;
using System.Runtime.CompilerServices;

namespace netDxf.Shadow.Geometry;

internal sealed class SnapshotAuxIndex
{
    private static readonly ConditionalWeakTable<ShadowSnapshot, SnapshotAuxIndex> Cache = new();

    public Dictionary<ObjectId, List<(ObjectId FilterId, ImmutableArray<ObjectId> IntermediateOwnerIds)>> SpatialFiltersByInsert { get; } = new();
    public ObjectId? WipeoutVariablesId { get; private set; }
    public List<ObjectId> SortentsTableIds { get; } = [];

    public static SnapshotAuxIndex Get(ShadowSnapshot snapshot) => Cache.GetValue(snapshot, Build);

    private static SnapshotAuxIndex Build(ShadowSnapshot snapshot)
    {
        var index = new SnapshotAuxIndex();
        foreach (var obj in snapshot.Objects.Values)
        {
            var typeName = obj.TypeName;
            if (typeName.EndsWith("DxfSpatialFilter", StringComparison.OrdinalIgnoreCase)
                || typeName.Equals("SPATIAL_FILTER", StringComparison.OrdinalIgnoreCase))
            {
                var sf = snapshot.Read(obj.Id);
                var cur = sf["Owner"];
                var intermediates = ImmutableArray.CreateBuilder<ObjectId>();
                for (var hop = 0; hop < 4 && cur.Id is { } curId; hop++)
                {
                    if (curId == obj.Id || intermediates.Contains(curId)) break;
                    AddSpatialFilter(index, curId, obj.Id, intermediates.ToImmutable());
                    intermediates.Add(curId);
                    if (!cur.Exists) break;
                    cur = cur["Owner"];
                }
            }
            else if (index.WipeoutVariablesId is null
                && (typeName.EndsWith("WipeoutVariables", StringComparison.OrdinalIgnoreCase)
                    || typeName.Equals("WIPEOUTVARIABLES", StringComparison.OrdinalIgnoreCase)))
            {
                index.WipeoutVariablesId = obj.Id;
            }
            else if (typeName.EndsWith("DxfSortentsTable", StringComparison.OrdinalIgnoreCase)
                || typeName.Equals("SORTENTSTABLE", StringComparison.OrdinalIgnoreCase))
            {
                index.SortentsTableIds.Add(obj.Id);
            }
        }
        return index;
    }

    private static void AddSpatialFilter(SnapshotAuxIndex index, ObjectId insertId, ObjectId filterId, ImmutableArray<ObjectId> intermediateOwnerIds)
    {
        if (!index.SpatialFiltersByInsert.TryGetValue(insertId, out var list))
        {
            list = [];
            index.SpatialFiltersByInsert[insertId] = list;
        }
        list.Add((filterId, intermediateOwnerIds));
    }
}

public sealed partial class CadSceneBuilder
{
    private (ShadowValue Entities, ShadowValue Definitions, ShadowValue Membership)? rootMembership;
    private CadScene BuildCore(ShadowSnapshot snapshot, SceneOptions options, CancellationToken cancellationToken)
    {
        if (options.MaximumDepth < 1 || options.MaximumOccurrences < 1 || !(options.LinetypeScale > 0) || !double.IsFinite(options.LinetypeScale)) throw new ArgumentOutOfRangeException(nameof(options));
        if (options.RootBlock is { } root && snapshot.Read(root).Object is not { Kind: ShadowObjectKind.Block })
            throw new ArgumentException("The scene root is not a source block.", nameof(options));
        if (options.RootBlock is null && !snapshot.Layout(options.Layout).Exists) throw new ArgumentException($"Unknown layout '{options.Layout}'.", nameof(options));
        if (!Enum.IsDefined(options.LinetypeAlignment)) throw new ArgumentOutOfRangeException(nameof(options));
        var auxIndex = SnapshotAuxIndex.Get(snapshot);
        var rootObj = snapshot.Document.Object;
        var docVarsReader = snapshot.Document["DrawingVariables"];
        var docVarsId = docVarsReader.Id;
        var docVarsObj = docVarsReader.Object;
        var globalScale = docVarsReader["LtScale"].Number(1) * options.LinetypeScale;
        if (!(globalScale > 0) || !double.IsFinite(globalScale))
            throw new ArgumentException("Effective linetype scale exceeds the numeric range.", nameof(options));
        var mirrTextField = docVarsReader["MirrText"];
        var mirrText = mirrTextField.Boolean(false) || mirrTextField.Number(0) != 0;
        var attMode = ParseAttMode(docVarsReader["AttMode"]);
        var xclipFrameOn = ReadXClipFrameEnabled(snapshot.Document, docVarsReader);

        var output = ImmutableArray.CreateBuilder<CadOccurrence>();
        var diagnostics = snapshot.Diagnostics.ToBuilder();
        var activeBlocks = new HashSet<ObjectId>();
        var visits = 0;
        if (options.RootBlock is { } activeRoot) activeBlocks.Add(activeRoot);
        var owner = options.RootBlock is { } blockRoot ? snapshot.Read(blockRoot) : snapshot.Layout(options.Layout)["AssociatedBlock"];
        var entities = owner["Entities"];
        var definitions = owner["AttributeDefinitions"];
        var entityMembership = entities.Value is ShadowValue.Sequence ? entities.Value : entities["$items"].Value;
        var definitionMembership = definitions.Value is ShadowValue.Sequence ? definitions.Value : definitions["$items"].Value;
        var membership = rootMembership is { } previous && ReferenceEquals(previous.Entities, entityMembership) && ReferenceEquals(previous.Definitions, definitionMembership)
            ? previous.Membership : new ShadowValue.Sequence([entityMembership, definitionMembership]);
        rootMembership = (entityMembership, definitionMembership, membership);
        var roots = ApplySortentsOrder(snapshot, auxIndex, owner, entities.Items).Concat(definitions.Items.Select(entry => entry["Value"]));
        if (!options.RootEntities.IsDefault)
        {
            if (options.RootEntities.Length > options.MaximumOccurrences || options.RootEntities.Distinct().Count() != options.RootEntities.Length)
                throw new ArgumentException("Choose a bounded set of unique display roots.", nameof(options));
            var members = roots.Select(item => item.Id).ToHashSet();
            if (options.RootEntities.Any(id => !members.Contains(id)))
                throw new ArgumentException("Every display root must belong to the displayed block or layout.", nameof(options));
            roots = options.RootEntities.Select(snapshot.Read);
        }
        var projectionVersion = ProjectionVersion;
        var rootTransaction = rootCache.Begin(snapshot, options, projectionVersion, membership, IsSnapshotCacheable);
        ShadowReadSet? rootReads = null;
        foreach (var entity in roots)
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (entity.Id is not { } rootId) continue;
            if (rootTransaction.TryGet(rootId, out var cached))
            {
                visits = checked(visits + cached.Visits);
                if (visits > options.MaximumOccurrences) throw new InvalidOperationException("Scene occurrence budget exceeded.");
                output.AddRange(cached.Occurrences); diagnostics.AddRange(cached.Diagnostics);
                continue;
            }
            rootReads = new();
            rootReads.Read(snapshot.Root, rootObj);
            if (docVarsId is { } dvId) rootReads.Read(dvId, docVarsObj);
            var start = output.Count; var issueStart = diagnostics.Count; var startVisits = visits;
            Visit(entity.Observe(rootReads), Affine3.Identity, [], string.Empty, null, default, [], [], 0);
            rootTransaction.Add(rootId, new(output.Skip(start).ToImmutableArray(), diagnostics.Skip(issueStart).ToImmutableArray(), rootReads.Freeze(), visits - startVisits));
        }
        var scene = new CadScene(snapshot.DocumentId, snapshot.Revision, options.Layout, output.ToImmutable(), diagnostics.ToImmutable());
        if (ProjectionVersion != projectionVersion)
            throw new InvalidOperationException("Projection resources changed during the build. Retry with the current resource revision.");
        rootTransaction.Commit();
        return scene;

        void Visit(ShadowReader entity, Affine3 matrix, ImmutableArray<ObjectId> insertPath, string prefix, CadStyle? inherited, ShadowReader inheritedLayer, ImmutableArray<ImmutableArray<Vec3>> clipPolygons, ImmutableArray<bool> clipInversions, int depth)
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (++visits > options.MaximumOccurrences) throw new InvalidOperationException("Scene occurrence budget exceeded.");
            if (depth > options.MaximumDepth) { diagnostics.Add(new("scene.depth", "Block nesting limit reached.", entity.Id)); return; }
            if (entity.Id is not { } id) return;
            var layer = entity["Layer"];
            if (layer["Name"].Text == "0" && inheritedLayer.Exists) layer = inheritedLayer;
            var style = ResolveStyle(entity, layer, inherited, globalScale);
            if (entity.Type == "Attribute")
            {
                if (attMode == 0) style = style with { Visible = false };
                else if (attMode == 2)
                {
                    var layerVis = !layer.Exists || (layer["IsVisible"].Boolean(true) && !layer["IsFrozen"].Boolean(false));
                    var parentVis = inherited?.Visible ?? true;
                    style = style with { Visible = layerVis && parentVis };
                }
            }
            if (style.LinetypeAlignment != options.LinetypeAlignment) style = style with { LinetypeAlignment = options.LinetypeAlignment };
            if (!options.IncludeInvisible && !style.Visible) return;
            var key = prefix + id.Value;
            var insertMirrored = depth > 0 && (matrix.X.X * matrix.Y.Y - matrix.X.Y * matrix.Y.X) < -1e-12;
            if (entity.Type == "Insert")
            {
                var block = entity["Block"];
                if (block.Id is not { } blockId) { diagnostics.Add(new("insert.block", "Insert has no block.", id)); return; }
                if (!activeBlocks.Add(blockId)) { diagnostics.Add(new("insert.cycle", "Cyclic block reference was not expanded.", id)); return; }
                var (insertClipLocal, insertClipInverted, insertClipDisplay) = ReadInsertSpatialFilterClip(entity, auxIndex, id);
                try
                {
                    foreach (var cell in InsertCells(entity, block, matrix, key, options.MaximumOccurrences))
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        var childClips = clipPolygons;
                        var childClipInvs = clipInversions;
                        if (!insertClipLocal.IsDefaultOrEmpty)
                        {
                            var worldClip = insertClipLocal.Select(cell.Transform.Point).ToImmutableArray();
                            if ((insertClipDisplay || xclipFrameOn) && worldClip.Length >= 3)
                            {
                                if (++visits > options.MaximumOccurrences) throw new InvalidOperationException("Scene occurrence budget exceeded.");
                                var curves = ImmutableArray.CreateBuilder<Curve3>(worldClip.Length);
                                for (var ci = 0; ci < worldClip.Length; ci++)
                                    curves.Add(new LineCurve(worldClip[ci], worldClip[(ci + 1) % worldClip.Length]));
                                var boundaryGeom = new CadGeometry([new CadContour(curves.MoveToImmutable(), true)]);
                                var boundaryOcc = cache.Occurrence(snapshot.DocumentId, cell.Key + "xclip-boundary", id, insertPath.Add(id), style, boundaryGeom, Affine3.Identity);
                                if (!clipPolygons.IsDefaultOrEmpty)
                                    boundaryOcc = boundaryOcc with { ClipPolygons = clipPolygons, ClipInversions = clipInversions };
                                output.Add(boundaryOcc);
                            }
                            childClips = childClips.Add(worldClip);
                            childClipInvs = childClipInvs.Add(insertClipInverted);
                        }
                        foreach (var child in block["Entities"].Items)
                            Visit(child, cell.Transform, insertPath.Add(id), cell.Key, style, layer, childClips, childClipInvs, depth + 1);
                        foreach (var attribute in entity["Attributes"].Items)
                            Visit(attribute, cell.AttributeTransform, insertPath.Add(id), cell.Key + "attribute/", style, layer, childClips, childClipInvs, depth + 1);
                    }
                }
                finally { activeBlocks.Remove(blockId); }
                return;
            }
            if (entity.Type is "StoredTable" or "Table")
            {
                var tableBlock = entity["References"].Items.FirstOrDefault(r => r.Object is { Kind: ShadowObjectKind.Block });
                if (tableBlock.Id is { } tableBlockId && activeBlocks.Add(tableBlockId))
                {
                    try
                    {
                        var children = tableBlock["Entities"].Items.ToImmutableArray();
                        if (children.Length > 0)
                        {
                            foreach (var child in children)
                                Visit(child, matrix, insertPath, key + "/", style, layer, clipPolygons, clipInversions, depth + 1);
                            return;
                        }
                    }
                    finally { activeBlocks.Remove(tableBlockId); }
                }
                ExpandTableBlockCells(entity, id, matrix, insertPath, key, style, layer, clipPolygons, clipInversions, depth);
            }
            if (entity.Type is "MultiLeader" or "MLeader")
            {
                var mlCtx = entity["Context"];
                var mlBlkRef = mlCtx.Exists && mlCtx["Block"]["Block"].Id is not null
                    ? mlCtx["Block"]["Block"]
                    : entity["Block"];
                if (mlBlkRef.Id is { } mlBlkId && activeBlocks.Add(mlBlkId))
                {
                    try
                    {
                        var blkInfo = mlCtx.Exists ? mlCtx["Block"] : default;
                        var loc = blkInfo.Exists && blkInfo["Position"].Exists ? blkInfo["Position"].Vector() : entity["BlockLocation"].Vector();
                        var sc = blkInfo.Exists && blkInfo["Scale"].Exists ? blkInfo["Scale"].Vector(new(1, 1, 1)) : entity["BlockScale"].Vector(new(1, 1, 1));
                        var rot = blkInfo.Exists && blkInfo["Rotation"].Exists ? blkInfo["Rotation"].Number(0) : entity["BlockRotation"].Number(0);
                        var mlNormal = entity["Normal"].Vector(Vec3.UnitZ);
                        var mlBasis = Affine3.ObjectCoordinates(mlNormal.Length > 1e-12 ? mlNormal : Vec3.UnitZ);
                        var blkOrigin = mlBlkRef["Origin"].Vector();
                        var mlLocal = Affine3.Move(loc) * mlBasis * Affine3.RotateZ(rot) * Affine3.Scale(sc) * Affine3.Move(-blkOrigin);
                        var mlCombined = matrix * mlLocal;
                        foreach (var child in mlBlkRef["Entities"].Items)
                            Visit(child, mlCombined, insertPath.Add(id), key + "/block/", style, layer, clipPolygons, clipInversions, depth + 1);
                        var boundByHandle = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                        var boundByIndex = new Dictionary<int, string>();
                        var mlAttrs = entity["BlockAttributes"].Exists ? entity["BlockAttributes"].Items : (blkInfo.Exists ? blkInfo["Attributes"].Items : Array.Empty<ShadowReader>());
                        foreach (var ba in mlAttrs)
                        {
                            var bText = ba["Text"].Exists ? ba["Text"].Text : ba["Value"].Text;
                            if (ba["AttributeDefinitionHandle"].Exists && !string.IsNullOrEmpty(ba["AttributeDefinitionHandle"].Text))
                                boundByHandle[ba["AttributeDefinitionHandle"].Text] = bText;
                            if (ba["AttributeDefinition"].Id is { } defId)
                                boundByHandle[defId.Value] = bText;
                            if (ba["Index"].Exists)
                                boundByIndex[(int)Math.Round(ba["Index"].Number(0))] = bText;
                        }
                        var attDefIdx = 0;
                        foreach (var entry in mlBlkRef["AttributeDefinitions"].Items)
                        {
                            var attDef = entry["Value"].Exists ? entry["Value"] : entry;
                            if (attDef.Id is not { } attDefId) { attDefIdx++; continue; }
                            var attHandle = attDef["Handle"].Text;
                            string? boundVal = null;
                            if (!string.IsNullOrEmpty(attHandle) && boundByHandle.TryGetValue(attHandle, out var bh)) boundVal = bh;
                            else if (boundByHandle.TryGetValue(attDefId.Value, out var bi)) boundVal = bi;
                            else if (boundByIndex.TryGetValue(attDefIdx, out var bx)) boundVal = bx;
                            attDefIdx++;
                            if (boundVal is null) continue;
                            try
                            {
                                var src = CadTextProjection.ReadDisplay(attDef);
                                var boundGeom = new CadGeometry([], Text: src.Text with { Content = boundVal });
                                var attLayer = attDef["Layer"];
                                if (attLayer["Name"].Text == "0" && layer.Exists) attLayer = layer;
                                var attStyle = ResolveStyle(attDef, attLayer, style, globalScale);
                                if (!options.IncludeInvisible && !attStyle.Visible) continue;
                                var occ = cache.Occurrence(snapshot.DocumentId, key + "/block/att/" + attDefId.Value, attDefId, insertPath.Add(id), attStyle, boundGeom, mlCombined);
                                occ = ApplyMirrText(occ, mirrText, (mlCombined.X.X * mlCombined.Y.Y - mlCombined.X.Y * mlCombined.Y.X) < -1e-12);
                                if (!clipPolygons.IsDefaultOrEmpty) occ = occ with { ClipPolygons = clipPolygons, ClipInversions = clipInversions };
                                output.Add(occ);
                            }
                            catch (Exception error) when (error is not OperationCanceledException)
                            {
                                diagnostics.Add(new("geometry.invalid", error.Message, attDefId, DiagnosticSeverity.Error));
                            }
                        }
                    }
                    finally { activeBlocks.Remove(mlBlkId); }
                }
            }
            foreach (var projector in projectors)
            {
                try
                {
                    if (!cache.TryProject(projector, entity, out var geometry, out var diagnostic, rootReads)) continue;
                    if (diagnostic is not null)
                    {
                        var diagCode = entity.Type == "Ole2Frame" && geometry.Image is null ? "geometry.unsupported" : "geometry.approximation";
                        diagnostics.Add(new(diagCode, diagnostic, id));
                    }
                    if (geometry.Components.IsDefaultOrEmpty)
                    {
                        var occ = cache.Occurrence(snapshot.DocumentId, key, id, insertPath, style, geometry, matrix);
                        occ = ApplyMirrText(occ, mirrText, insertMirrored);
                        if (!clipPolygons.IsDefaultOrEmpty) occ = occ with { ClipPolygons = clipPolygons, ClipInversions = clipInversions };
                        output.Add(occ);
                    }
                    else
                    {
                        var components = new List<CadOccurrence>();
                        Emit(geometry, key, style, 0, components);
                        output.AddRange(components);
                    }
                    return;
                }
                catch (Exception error) when (error is not OperationCanceledException)
                {
                    diagnostics.Add(new("geometry.invalid", error.Message, id, DiagnosticSeverity.Error));
                    return;
                }
            }
            if (entity.Type.EndsWith("Dimension", StringComparison.Ordinal) && entity["Block"].Id is { } dimensionBlock)
            {
                if (!activeBlocks.Add(dimensionBlock)) { diagnostics.Add(new("dimension.cycle", "Cyclic dimension block.", id)); return; }
                try { foreach (var child in entity["Block"]["Entities"].Items) Visit(child, matrix, insertPath.Add(id), key + "/", style, layer, clipPolygons, clipInversions, depth + 1); }
                finally { activeBlocks.Remove(dimensionBlock); }
                return;
            }
            diagnostics.Add(new("geometry.unsupported", $"No semantic projector for {entity.Type}; all public source data remains in the snapshot.", id));

            void ExpandTableBlockCells(ShadowReader table, ObjectId tableId, Affine3 tableMatrix,
                ImmutableArray<ObjectId> path, string tableKey, CadStyle tableStyle, ShadowReader tableLayer,
                ImmutableArray<ImmutableArray<Vec3>> clips, ImmutableArray<bool> clipInvs, int currentDepth)
            {
                var grid = table["Grid"];
                var rowHeightsSrc = grid.Exists && grid["RowHeights"].Exists ? grid["RowHeights"] : table["RowHeights"];
                var colWidthsSrc = grid.Exists && grid["ColumnWidths"].Exists ? grid["ColumnWidths"] : table["ColumnWidths"];
                var rowHeights = rowHeightsSrc.Items.Select(r => Math.Max(0.5, r.Number(5.0))).ToArray();
                var colWidths = colWidthsSrc.Items.Select(c => Math.Max(1.0, c.Number(20.0))).ToArray();
                if (rowHeights.Length == 0 || colWidths.Length == 0) return;

                var nRows = rowHeights.Length;
                var nCols = colWidths.Length;
                var rawNormal = table["Normal"].Vector(Vec3.UnitZ);
                var basis = Affine3.ObjectCoordinates(rawNormal.Length > 1e-12 ? rawNormal : Vec3.UnitZ);
                var pos = table["Position"].Vector();
                var hDirRaw = table["HorizontalDirection"].Vector();
                var xDir = hDirRaw.Length > 1e-9 ? hDirRaw / hDirRaw.Length : basis.X;
                var yRaw = Vec3.Cross(basis.Z, xDir);
                Vec3 yDir;
                if (yRaw.Length > 1e-9)
                {
                    yDir = yRaw / yRaw.Length;
                }
                else
                {
                    xDir = basis.X;
                    yDir = basis.Y;
                }
                var cellBasis = new Affine3(xDir, yDir, basis.Z, Vec3.Zero);

                var rowOffsets = new double[nRows + 1];
                for (var r = 0; r < nRows; r++) rowOffsets[r + 1] = rowOffsets[r] + rowHeights[r];
                var colOffsets = new double[nCols + 1];
                for (var c = 0; c < nCols; c++) colOffsets[c + 1] = colOffsets[c] + colWidths[c];

                var cellsArr = (grid.Exists && grid["Cells"].Exists ? grid["Cells"] : table["Cells"]).Items.ToImmutableArray();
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

                var covered = new bool[nRows, nCols];
                var observedDoc = table.Resolve(snapshot.Root);
                var docBlocks = observedDoc.Exists ? observedDoc["Blocks"].Items.ToArray() : [];

                for (var r = 0; r < nRows; r++)
                {
                    for (var c = 0; c < nCols; c++)
                    {
                        if (covered[r, c] || !cellMap.TryGetValue((r, c), out var cell)) continue;
                        string? tagBlockHandle = null;
                        double? tagBlockScale = null;
                        double? tagBlockRotation = null;
                        int? tagColSpan = null;
                        int? tagRowSpan = null;
                        bool? tagAutoFit = null;
                        var tagsField = cell["Tags"];
                        if (tagsField.Exists)
                        {
                            foreach (var tag in tagsField.Items)
                            {
                                var code = (int)Math.Round(tag["Code"].Number(-1));
                                var valField = tag["Value"];
                                switch (code)
                                {
                                    case 340:
                                    {
                                        var h = valField.Text.Trim();
                                        if (!string.IsNullOrEmpty(h) && h != "0") tagBlockHandle = h;
                                        break;
                                    }
                                    case 144:
                                    {
                                        var v = valField.Number(double.NaN);
                                        if (double.IsFinite(v) && v > 1e-9) tagBlockScale = v;
                                        break;
                                    }
                                    case 145:
                                    {
                                        var v = valField.Number(double.NaN);
                                        if (double.IsFinite(v)) tagBlockRotation = v;
                                        break;
                                    }
                                    case 175:
                                    {
                                        var v = (int)Math.Round(valField.Number(0));
                                        if (v > 1) tagColSpan = v;
                                        break;
                                    }
                                    case 176:
                                    {
                                        var v = (int)Math.Round(valField.Number(0));
                                        if (v > 1) tagRowSpan = v;
                                        break;
                                    }
                                    case 174:
                                    case 284:
                                    {
                                        var t = valField.Text.Trim();
                                        tagAutoFit = t != "0" && !t.Equals("false", StringComparison.OrdinalIgnoreCase);
                                        break;
                                    }
                                }
                            }
                        }

                        var rawRs = cell["RowSpan"].Exists ? (int)Math.Round(cell["RowSpan"].Number(1)) : (tagRowSpan ?? 1);
                        var rawCs = cell["ColumnSpan"].Exists ? (int)Math.Round(cell["ColumnSpan"].Number(1)) : (tagColSpan ?? 1);
                        var rs = Math.Clamp(rawRs, 1, nRows - r);
                        var cs = Math.Clamp(rawCs, 1, nCols - c);
                        for (var dr = 0; dr < rs; dr++)
                            for (var dc = 0; dc < cs; dc++)
                                if (dr > 0 || dc > 0) covered[r + dr, c + dc] = true;

                        var cellType = (int)Math.Round(cell["CellType"].Exists ? cell["CellType"].Number(1) : cell["StoredType"].Number(1));
                        var blockName = cell["BlockName"].Text;
                        var blockRef = cell["Block"];
                        if (cellType != 2 && string.IsNullOrWhiteSpace(blockName) && blockRef.Id is null && tagBlockHandle is null) continue;

                        ShadowReader targetBlock = blockRef.Id is { } refId ? table.Resolve(refId) : default;
                        if (targetBlock.Id is null && (!string.IsNullOrWhiteSpace(blockName) || tagBlockHandle is not null))
                        {
                            foreach (var blk in docBlocks)
                            {
                                var candidate = blk["Value"].Exists ? blk["Value"] : blk;
                                var matchesName = !string.IsNullOrWhiteSpace(blockName)
                                    && string.Equals(candidate["Name"].Text, blockName, StringComparison.OrdinalIgnoreCase);
                                var matchesHandle = tagBlockHandle is not null
                                    && (string.Equals(candidate["Handle"].Text.Trim(), tagBlockHandle, StringComparison.OrdinalIgnoreCase)
                                        || string.Equals(candidate["Record"]["Handle"].Text.Trim(), tagBlockHandle, StringComparison.OrdinalIgnoreCase));
                                if (matchesName || matchesHandle)
                                {
                                    targetBlock = candidate.Id is { } cid ? table.Resolve(cid) : candidate;
                                    break;
                                }
                            }
                        }
                        if (targetBlock.Id is not { } cellBlkId || !activeBlocks.Add(cellBlkId)) continue;
                        try
                        {
                            var blkChildren = targetBlock["Entities"].Items.ToImmutableArray();
                            if (blkChildren.Length == 0) continue;

                            var blkBounds = Bounds2.Empty;
                            foreach (var child in blkChildren)
                            {
                                foreach (var projector in projectors)
                                {
                                    try
                                    {
                                        if (projector.TryProject(child, out var g, out _))
                                        {
                                            blkBounds = blkBounds.Union(ComputeGeometryBounds(g));
                                            break;
                                        }
                                    }
                                    catch (Exception ex) when (ex is not OperationCanceledException)
                                    {
                                    }
                                }
                            }

                            var x0 = colOffsets[c];
                            var x1 = colOffsets[c + cs];
                            var y0 = rowOffsets[r];
                            var y1 = rowOffsets[r + rs];
                            var cw = Math.Max(1e-6, x1 - x0);
                            var rh = Math.Max(1e-6, y1 - y0);
                            var pad = Math.Min(cw, rh) * 0.08;
                            var availW = Math.Max(1e-6, cw - 2.0 * pad);
                            var availH = Math.Max(1e-6, rh - 2.0 * pad);
                            var explicitScale = cell["BlockScale"].Exists
                                ? cell["BlockScale"].Number(0)
                                : (tagBlockScale ?? 0.0);
                            var autoFit = cell["AutoFit"].Exists
                                ? cell["AutoFit"].Boolean(explicitScale <= 1e-9)
                                : (tagAutoFit ?? (explicitScale <= 1e-9));
                            double fitScale;
                            if (!autoFit && explicitScale > 1e-9 && double.IsFinite(explicitScale))
                            {
                                fitScale = explicitScale;
                            }
                            else if (!blkBounds.IsEmpty && (blkBounds.Width > 1e-9 || blkBounds.Height > 1e-9))
                            {
                                var sx = blkBounds.Width > 1e-9 ? availW / blkBounds.Width : double.PositiveInfinity;
                                var sy = blkBounds.Height > 1e-9 ? availH / blkBounds.Height : double.PositiveInfinity;
                                var s = Math.Min(sx, sy);
                                fitScale = double.IsFinite(s) && s > 1e-9 ? s : 1.0;
                            }
                            else
                            {
                                fitScale = 1.0;
                            }
                            var blkCenter = !blkBounds.IsEmpty
                                ? new Vec3(0.5 * (blkBounds.MinX + blkBounds.MaxX), 0.5 * (blkBounds.MinY + blkBounds.MaxY))
                                : targetBlock["Origin"].Vector();
                            var cellCenter = pos + xDir * (0.5 * (x0 + x1)) - yDir * (0.5 * (y0 + y1));
                            var blkRot = cell["BlockRotation"].Exists
                                ? cell["BlockRotation"].Number(0)
                                : (tagBlockRotation ?? 0.0);
                            var cellTransform = tableMatrix
                                * Affine3.Move(cellCenter)
                                * cellBasis
                                * Affine3.RotateZ(blkRot)
                                * Affine3.Scale(new(fitScale, fitScale, fitScale))
                                * Affine3.Move(-blkCenter);
                            var cellPrefix = $"{tableKey}/cell[{r},{c}]/";
                            foreach (var child in blkChildren)
                                Visit(child, cellTransform, path.Add(tableId), cellPrefix, tableStyle, tableLayer, clips, clipInvs, currentDepth + 1);
                        }
                        finally { activeBlocks.Remove(cellBlkId); }
                    }
                }
            }

            void Emit(CadGeometry geometry, string componentKey, CadStyle componentStyle, int componentDepth, List<CadOccurrence> components)
            {
                cancellationToken.ThrowIfCancellationRequested();
                if (componentDepth > options.MaximumDepth) throw new InvalidOperationException("Component nesting budget exceeded.");
                if (geometry.Components.IsDefaultOrEmpty)
                {
                    if (componentStyle.LinetypeAlignment != options.LinetypeAlignment)
                        componentStyle = componentStyle with { LinetypeAlignment = options.LinetypeAlignment };
                    var occ = cache.Occurrence(snapshot.DocumentId, componentKey, id, insertPath, componentStyle, geometry, matrix);
                    occ = ApplyMirrText(occ, mirrText, insertMirrored);
                    if (!clipPolygons.IsDefaultOrEmpty) occ = occ with { ClipPolygons = clipPolygons, ClipInversions = clipInversions };
                    components.Add(occ);
                    return;
                }
                if (!geometry.Contours.IsDefaultOrEmpty || geometry.Text is not null || geometry.Image is not null || !geometry.Regions.IsDefaultOrEmpty || !geometry.Strokes.IsDefaultOrEmpty || !geometry.DisplayContours.IsDefaultOrEmpty)
                    throw new ArgumentException("Composite containers cannot mix component and primitive geometry.");
                var seen = new HashSet<string>(StringComparer.Ordinal);
                foreach (var component in geometry.Components)
                {
                    if (++visits > options.MaximumOccurrences) throw new InvalidOperationException("Scene occurrence budget exceeded.");
                    if (string.IsNullOrEmpty(component.Key) || !seen.Add(component.Key)) throw new ArgumentException("Component keys must be nonempty and unique.");
                    Emit(component.Geometry, componentKey + "/part[" + component.Key.Length + "]:" + component.Key,
                        component.Style?.Resolve(componentStyle, ResolveLayerStyle(layer, globalScale), options.LinetypeScale) ?? componentStyle, componentDepth + 1, components);
                }
            }
        }
    }

    private static IEnumerable<ShadowReader> ApplySortentsOrder(ShadowSnapshot snapshot, SnapshotAuxIndex auxIndex, ShadowReader ownerBlock, IEnumerable<ShadowReader> entities)
    {
        var list = entities as IReadOnlyList<ShadowReader> ?? entities.ToList();
        if (list.Count <= 1 || auxIndex.SortentsTableIds.Count == 0) return list;
        var blockRecordId = ownerBlock["Record"].Id;
        Dictionary<ObjectId, ulong>? orderById = null;
        foreach (var tableId in auxIndex.SortentsTableIds)
        {
            var table = snapshot.Read(tableId);
            if (blockRecordId is not null && table["BlockRecord"].Id is { } tblBlock && tblBlock != blockRecordId) continue;
            var entries = table["Entries"].Items.ToList();
            if (entries.Count == 0) continue;
            orderById ??= new Dictionary<ObjectId, ulong>(entries.Count);
            for (var i = 0; i < entries.Count; i++)
            {
                var entry = entries[i];
                var targetId = entry["Entity"].Id ?? entry["Target"].Id;
                if (targetId is null) continue;
                var sortHex = entry["SortHandle"].Text;
                var rank = !string.IsNullOrEmpty(sortHex) && ulong.TryParse(sortHex, System.Globalization.NumberStyles.HexNumber,
                    System.Globalization.CultureInfo.InvariantCulture, out var parsed) ? parsed : (ulong)i;
                orderById[targetId.Value] = rank;
            }
        }
        if (orderById is null || orderById.Count == 0) return list;
        return list
            .Select((ent, idx) => (Entity: ent, Rank: ent.Id is { } eid && orderById.TryGetValue(eid, out var r) ? r : ulong.MaxValue, Index: idx))
            .OrderBy(x => x.Rank).ThenBy(x => x.Index)
            .Select(x => x.Entity);
    }

    private static int ParseAttMode(ShadowReader value)
    {
        if (!value.Exists) return 1;
        var text = value.Text;
        if (string.Equals(text, "None", StringComparison.OrdinalIgnoreCase) || text == "0") return 0;
        if (string.Equals(text, "All", StringComparison.OrdinalIgnoreCase) || text == "2") return 2;
        if (string.Equals(text, "Normal", StringComparison.OrdinalIgnoreCase) || text == "1") return 1;
        var n = value.Number(1);
        return double.IsFinite(n) ? (int)Math.Round(n) : 1;
    }

    private static CadOccurrence ApplyMirrText(CadOccurrence occ, bool mirrText, bool insertMirrored)
    {
        if (mirrText || !insertMirrored || occ.Geometry.Text is not { } text) return occ;
        var det2d = text.XAxis.X * text.YAxis.Y - text.XAxis.Y * text.YAxis.X;
        if (det2d >= -1e-12) return occ;
        CadText unmirrored;
        if (text.YAxis.Y < 0 && text.XAxis.X >= 0)
        {
            var align = text.Alignment.Contains("Top", StringComparison.Ordinal) ? text.Alignment.Replace("Top", "Bottom", StringComparison.Ordinal)
                : text.Alignment.Contains("Bottom", StringComparison.Ordinal) ? text.Alignment.Replace("Bottom", "Top", StringComparison.Ordinal)
                : text.Alignment.Contains("Baseline", StringComparison.Ordinal) ? text.Alignment.Replace("Baseline", "Top", StringComparison.Ordinal)
                : text.Alignment;
            unmirrored = text with { YAxis = -text.YAxis, Alignment = align };
        }
        else
        {
            var align = text.Alignment.Contains("Left", StringComparison.Ordinal) ? text.Alignment.Replace("Left", "Right", StringComparison.Ordinal)
                : text.Alignment.Contains("Right", StringComparison.Ordinal) ? text.Alignment.Replace("Right", "Left", StringComparison.Ordinal)
                : text.Alignment;
            unmirrored = text with { XAxis = -text.XAxis, Alignment = align };
        }
        return occ with { Geometry = occ.Geometry with { Text = unmirrored } };
    }

    private static Affine3? ParseMatrix4x3(ShadowReader reader)
    {
        if (!reader.Exists) return null;
        var items = reader.Items.ToArray();
        if (items.Length < 12) return null;
        var m = new double[12];
        for (var i = 0; i < 12; i++)
        {
            var v = items[i].Number(double.NaN);
            if (!double.IsFinite(v)) return null;
            m[i] = v;
        }
        return new Affine3(
            new Vec3(m[0], m[4], m[8]),
            new Vec3(m[1], m[5], m[9]),
            new Vec3(m[2], m[6], m[10]),
            new Vec3(m[3], m[7], m[11]));
    }

    private static Bounds2 ComputeGeometryBounds(CadGeometry geometry)
    {
        var bounds = Bounds2.Empty;
        var sampleOpts = new SamplingOptions(0.1);
        void IncludeContours(ImmutableArray<CadContour> contours)
        {
            if (contours.IsDefaultOrEmpty) return;
            foreach (var c in contours)
            {
                if (c.Curves.IsDefaultOrEmpty) continue;
                foreach (var cv in c.Curves)
                {
                    if (cv is LineCurve line)
                    {
                        bounds = bounds.Include(line.A).Include(line.B);
                    }
                    else
                    {
                        foreach (var pt in CurveSampler.Sample(cv, sampleOpts))
                            bounds = bounds.Include(pt);
                    }
                }
            }
        }
        IncludeContours(geometry.Contours);
        if (!geometry.Regions.IsDefaultOrEmpty)
            foreach (var r in geometry.Regions)
                IncludeContours(r.Contours);
        if (!geometry.Strokes.IsDefaultOrEmpty)
            foreach (var sg in geometry.Strokes)
                IncludeContours(sg.Contours);
        if (geometry.Image is { Visible: true } img && !img.Corners.IsDefaultOrEmpty)
            foreach (var pt in img.Corners)
                bounds = bounds.Include(pt);
        if (geometry.Text is { } txt)
            bounds = bounds.Include(txt.Origin);
        if (!geometry.Components.IsDefaultOrEmpty)
            foreach (var comp in geometry.Components)
                bounds = bounds.Union(ComputeGeometryBounds(comp.Geometry));
        return bounds;
    }

    private static bool ReadXClipFrameEnabled(ShadowReader doc, ShadowReader docVars)
    {
        if (doc.Exists && doc["XClipFrame"].Exists)
            return (int)Math.Round(doc["XClipFrame"].Number(0)) != 0;
        var custom = docVars.Exists ? docVars["CustomVariables"] : default;
        if (!custom.Exists) return false;
        foreach (var item in custom.Items)
        {
            if (string.Equals(item["Name"].Text, "$XCLIPFRAME", StringComparison.OrdinalIgnoreCase))
            {
                var val = item["Value"];
                var n = val.Number(double.NaN);
                if (double.IsFinite(n)) return (int)Math.Round(n) != 0;
                if (int.TryParse(val.Text.Trim(), System.Globalization.NumberStyles.Integer,
                    System.Globalization.CultureInfo.InvariantCulture, out var parsed))
                    return parsed != 0;
            }
        }
        return false;
    }

    private static (ImmutableArray<Vec3> Polygon, bool Inverted, bool DisplayBoundary) ReadInsertSpatialFilterClip(ShadowReader insert, SnapshotAuxIndex auxIndex, ObjectId insertId)
    {
        if (!auxIndex.SpatialFiltersByInsert.TryGetValue(insertId, out var candidates)) return ([], false, false);
        foreach (var (filterId, intermediateOwnerIds) in candidates)
        {
            foreach (var dictId in intermediateOwnerIds) _ = insert.Resolve(dictId).Object;
            var sf = insert.Resolve(filterId);
            if (!sf["IsClippingEnabled"].Boolean(sf["Enabled"].Boolean(true))) continue;
            var inverted = sf["IsInverted"].Boolean(sf["Inverted"].Boolean(false));
            var displayBoundary = sf["DisplayBoundary"].Boolean(false);
            var sfOrigin = sf["Origin"].Vector();
            var sfRawNormal = sf["Normal"].Vector(Vec3.UnitZ);
            var sfBasis = Affine3.ObjectCoordinates(sfRawNormal.Length > 1e-12 ? sfRawNormal : Vec3.UnitZ);
            var sfFrame = Affine3.Move(sfOrigin) * sfBasis;
            var clipXf = ParseMatrix4x3(sf["ClipBoundaryTransform"]) ?? ParseMatrix4x3(sf["BlockTransform"]) ?? Affine3.Identity;
            var invInsXf = ParseMatrix4x3(sf["InverseInsertTransform"]) ?? Affine3.Identity;
            var clipToBlock = invInsXf * clipXf * sfFrame;
            var rawPts = sf["Boundary"].Items.Select(v => v.Vector()).ToArray();
            Vec3[] expanded;
            if (rawPts.Length == 2)
            {
                var a = rawPts[0]; var b = rawPts[1];
                expanded = [new(a.X, a.Y), new(b.X, a.Y), new(b.X, b.Y), new(a.X, b.Y)];
            }
            else if (rawPts.Length >= 3) expanded = rawPts;
            else continue;
            return (expanded.Select(p => clipToBlock.Point(new Vec3(p.X, p.Y, 0))).ToImmutableArray(), inverted, displayBoundary);
        }
        return ([], false, false);
    }

}
