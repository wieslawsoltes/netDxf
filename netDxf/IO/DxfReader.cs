#region netDxf library licensed under the MIT License
// 
//                       netDxf library
// Copyright (c) Daniel Carvajal (haplokuon@gmail.com)
// 
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// 
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// 
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// 
#endregion

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using netDxf.Blocks;
using netDxf.Collections;
using netDxf.Entities;
using netDxf.Header;
using netDxf.Objects;
using netDxf.Tables;
using netDxf.Units;
using Attribute = netDxf.Entities.Attribute;
using Image = netDxf.Entities.Image;
using Point = netDxf.Entities.Point;
using Trace = netDxf.Entities.Trace;

namespace netDxf.IO
{
    /// <summary>
    /// Low level DXF reader
    /// </summary>
    internal sealed partial class DxfReader
    {
        #region private fields

        private bool isBinary;

        private ICodeValueReader chunk;
        private DxfDocument doc;

        // counter to create unique names for ShapeStyles
        private int shapeStyleCounter;

        // default name for null reference files or containing invalid characters
        private const string FileNotValid = "FILE_NOT_VALID";

        // here we will store strings already decoded <string: original, string: decoded>
        private Dictionary<string, string> decodedStrings;

        // blocks records <string: name, string: blockRecord>
        private Dictionary<string, BlockRecord> blockRecords;

        // entities, they will be processed at the end <Entity: entity, string: owner handle>.
        private Dictionary<DxfObject, string> entityList;

        // Viewports, they will be processed at the end <Entity: Viewport, string: clipping boundary handle>.
        private Dictionary<Viewport, string> viewports;

        private Dictionary<Hatch, List<HatchBoundaryPath>> hatchToPaths;
        // HatchBoundaryPaths, they will be processed at the end <Entity: HatchBoundaryPath, string: entity contour handle>.
        private Dictionary<HatchBoundaryPath, List<string>> hatchContours;

        // in nested blocks (blocks that contains Insert entities) the block definition might be defined AFTER the block that references them
        // temporarily these variables will store information to post process the nested block list
        private Dictionary<Insert, string> nestedInserts;
        private Dictionary<Dimension, string> nestedDimensions;

        // the named dictionary is the only one we are interested, it is always the first that appears in the section
        // It consists solely of associated pairs of entry names and hard ownership pointer references to the associated object.
        private DictionaryObject namedDictionary;
        // <string: dictionary handle, DictionaryObject: dictionary>
        private Dictionary<string, DictionaryObject> dictionaries;

        // variables for post-processing
        private Dictionary<Leader, string> leaderAnnotation;
        private Dictionary<Block, List<EntityObject>> blockEntities;
        private Dictionary<Group, List<string>> groupEntities;
        private Dictionary<Viewport, List<Layer>> viewportFrozenLayers;

        // the order of each table group in the tables section may vary
        private Dictionary<DimensionStyle, string[]> dimStyleToHandles;

        // layer and dimension styles for post-processing
        private List<Layer> layers;
        private List<DimensionStyle> dimensionStyles;

        // complex linetypes for post-processing
        private List<Linetype> complexLinetypes;
        private Dictionary<LinetypeSegment, string> linetypeSegmentStyleHandles;
        private Dictionary<LinetypeShapeSegment, short> linetypeShapeSegmentToNumber;

        // XData for table objects
        private Dictionary<DxfObject, List<XData>> tableXData;
        private Dictionary<DxfObject, List<XData>> tableEntryXData;

        // the MLineStyles are defined, in the objects section, AFTER the MLine that references them,
        // temporarily this variables will store information to post process the MLine list
        private Dictionary<MLine, string> mLineToStyleNames;
        private Dictionary<MLine, string> mLineToStyleHandles;

        // the ImageDefinition are defined, in the objects section AFTER the Image that references them,
        // temporarily these variables will store information to post process the Image list
        private Dictionary<Image, string> imgToImgDefHandles;
        private Dictionary<string, ImageDefinition> imgDefHandles;

        // the UnderlayDefinitions are defined, in the objects section, AFTER the Underlay entity that references them,
        // temporarily this variables will store information to post process the Underlay list
        private Dictionary<Underlay, string> underlayToDefinitionHandles;
        private Dictionary<string, UnderlayDefinition> underlayDefHandles;

        // temporarily this dictionary will store information to check any possible errors on model and paper space layouts
        private Dictionary<string, BlockRecord> blockRecordPointerToLayout;
        private List<Layout> orphanLayouts;

        // layer state manager handle, this is stored in the Layer table and points to a dictionary in the Objects section
        private string layerStateManagerDictionaryHandle;

        // XRecords
        private Dictionary<string, XRecord> xRecords;

        #endregion

        #region constructors

        #endregion

        #region public methods

        /// <summary>
        /// Reads the whole stream.
        /// </summary>
        /// <param name="stream">Stream.</param>
        /// <param name="supportFolders">List of the document support folders.</param>
        public DxfDocument Read(Stream stream, SupportFolders supportFolders)
        {
            if (stream == null)
            {
                throw new ArgumentNullException(nameof(stream));
            }

            DxfVersion version = DxfDocument.CheckDxfFileVersion(stream, out this.isBinary);

            if (version < DxfVersion.AutoCad2000)
            {
                throw new DxfVersionNotSupportedException(string.Format("DXF file version not supported : {0}.", version), version);
            }

            Encoding encoding;
            if (version < DxfVersion.AutoCad2007)
            {
                DxfCodePageHelper.EnsureCodePagesRegistered();

                string dwgCodePage = CheckHeaderVariable(stream, HeaderVariableCode.DwgCodePage, out this.isBinary);
                encoding = ResolveLegacyCodePageEncoding(dwgCodePage);
            }
            else
            {
                encoding = Encoding.UTF8;
            }

            if (this.isBinary)
            {
                this.chunk = new BinaryCodeValueReader(new BinaryReader(stream), encoding);
            }
            else
            {
                this.chunk = new TextCodeValueReader(new StreamReader(stream, encoding, true));
            }

            
            this.chunk = new DatabaseMetadataReader(this.chunk, this.entityDatabaseMetadata, this.sourceObjectIdentities);

            this.doc = new DxfDocument(new HeaderVariables(), false, supportFolders);
            this.shapeStyleCounter = 0;

            this.entityList = new Dictionary<DxfObject, string>();
            this.viewports = new Dictionary<Viewport, string>();
            this.hatchToPaths = new Dictionary<Hatch, List<HatchBoundaryPath>>();
            this.hatchContours = new Dictionary<HatchBoundaryPath, List<string>>();
            this.decodedStrings = new Dictionary<string, string>();
            this.leaderAnnotation = new Dictionary<Leader, string>();
            this.viewportFrozenLayers = new Dictionary<Viewport, List<Layer>>();

            //tables
            this.tableXData = new Dictionary<DxfObject, List<XData>>() ;
            this.tableEntryXData = new Dictionary<DxfObject, List<XData>>();
            this.dimStyleToHandles = new Dictionary<DimensionStyle, string[]>();
            this.layers = new List<Layer>();
            this.dimensionStyles = new List<DimensionStyle>();
            this.complexLinetypes = new List<Linetype>();
            this.linetypeSegmentStyleHandles = new Dictionary<LinetypeSegment, string>();
            this.linetypeShapeSegmentToNumber = new Dictionary<LinetypeShapeSegment, short>();

            // blocks
            this.nestedInserts = new Dictionary<Insert, string>();
            this.nestedDimensions = new Dictionary<Dimension, string>();
            this.blockRecords = new Dictionary<string, BlockRecord>(StringComparer.OrdinalIgnoreCase);
            this.blockEntities = new Dictionary<Block, List<EntityObject>>();

            // objects
            this.dictionaries = new Dictionary<string, DictionaryObject>(StringComparer.OrdinalIgnoreCase);
            this.groupEntities = new Dictionary<Group, List<string>>();
            this.imgDefHandles = new Dictionary<string, ImageDefinition>(StringComparer.OrdinalIgnoreCase);
            this.imgToImgDefHandles = new Dictionary<Image, string>();
            this.mLineToStyleNames = new Dictionary<MLine, string>();
            this.mLineToStyleHandles = new Dictionary<MLine, string>();
            this.underlayToDefinitionHandles = new Dictionary<Underlay, string>();
            this.underlayDefHandles = new Dictionary<string, UnderlayDefinition>(StringComparer.OrdinalIgnoreCase);
            this.layerStateManagerDictionaryHandle = string.Empty;
            this.xRecords = new Dictionary<string, XRecord>(StringComparer.OrdinalIgnoreCase);


            // for layouts errors workarounds
            this.blockRecordPointerToLayout = new Dictionary<string, BlockRecord>(StringComparer.OrdinalIgnoreCase);
            this.orphanLayouts = new List<Layout>();

            this.chunk.Next();

            // read the comments at the head of the file, any other comments will be ignored
            // they sometimes hold information about the program that has generated the DXF
            // binary files do not contain any comments
            this.doc.Comments.Clear();
            while (this.chunk.Code == 999)
            {
                this.doc.Comments.Add(this.chunk.ReadString());
                this.chunk.Next();
            }

            // All typed record parsers see the same non-comment tag sequence.
            // Raw documents continue to expose every original comment/tag.
            ((DatabaseMetadataReader)this.chunk).SkipComments();


            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndOfFile))
            {
                if (this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.BeginSection)
                {
                    this.chunk.Next();
                    if (this.chunk.Code == 2)
                    {
                        switch (this.chunk.ReadString())
                        {
                            case DxfObjectCode.HeaderSection:
                                this.ReadHeader();
                                break;
                            case DxfObjectCode.ClassesSection:
                                this.ReadClasses();
                                break;
                            case DxfObjectCode.TablesSection:
                                this.ReadTables();
                                break;
                            case DxfObjectCode.BlocksSection:
                                this.EnsureTableCollections();
                                this.ReadBlocks();
                                break;
                            case DxfObjectCode.EntitiesSection:
                                this.EnsureTableCollections();
                                this.ReadEntities();
                                break;
                            case DxfObjectCode.ObjectsSection:
                                this.EnsureTableCollections();
                                this.ReadObjects();
                                break;
                            case DxfObjectCode.ThumbnailImageSection:
                                this.ReadThumbnailImage();
                                break;
                            case DxfObjectCode.AcdsDataSection:
                                this.ReadAcdsData();
                                break;
                            default:
                                this.ReadUnknowData();
                                break;
                        }
                    }
                }
                if (this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndOfFile)
                {
                    break;
                }
                this.chunk.Next();
            }

            // Optional sections may be absent in minimal or entity-only exports.
            // Establish the model-space graph before resolving deferred entities.
            this.EnsureTableCollections();
            if (this.doc.Layouts == null)
            {
                this.EnsureObjectCollections();
                this.AdvanceSyntheticHandleSeed();
                this.RelinkOrphanLayouts();
            }

            // Reject physical ambiguity before adding retained entity identities to collections.
            this.ValidateSourceIdentityDeclarations();
            // perform all necessary post processes
            this.AdvanceSyntheticHandleSeed();
            this.PostProcesses();
            this.ResolveInsertSequenceOwners();
            this.ResolveMTextColumnLinks();
            this.ResolveUcsReferences();
            this.ImportDatabaseObjects();
            this.ResolveStoredPolylineRecords();
            this.ResolveStoredPolygonMeshRecords();
            this.ResolveStoredPolyfaceMeshRecords();
            this.ResolveStoredPolyline2DRecords();
            this.ResolveMultiLeaderReferences();
            this.ResolveStoredTables();
            this.ResolveSections();
            this.ResolveViewSections();
            this.ResolveOpaqueEntities();

            // to play safe we will add the default table objects to the document in case they do not exist,
            // if they already present nothing is overridden
            this.AdvanceSyntheticHandleSeed();
            // add default layer
            this.doc.Layers.Add(Layer.Default);

            // add default line types
            this.doc.Linetypes.Add(Linetype.ByLayer);
            this.doc.Linetypes.Add(Linetype.ByBlock);
            this.doc.Linetypes.Add(Linetype.Continuous);

            // add default text style
            this.doc.TextStyles.Add(TextStyle.Default);

            // add default application registry
            this.doc.ApplicationRegistries.Add(ApplicationRegistry.Default);

            // add default dimension style
            this.doc.DimensionStyles.Add(DimensionStyle.Default);

            // add default MLine style
            this.doc.MlineStyles.Add(MLineStyle.Default);

            this.doc.Entities.ActiveLayout = Layout.ModelSpaceName;

            return this.doc;
        }

        #endregion

        #region sections methods

        private void ReadHeader()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.HeaderSection);

            Vector3 ucsOrg = Vector3.Zero;
            Vector3 ucsXDir = Vector3.UnitX;
            Vector3 ucsYDir = Vector3.UnitY;
            bool hasInsUnits = false;
            DrawingUnits headerInsUnits = this.doc.DrawingVariables.InsUnits;

            this.ReadNextHeaderTag();
            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSection))
            {
                if (this.chunk.Code == 0)
                {
                    if (this.chunk.ReadString() == DxfObjectCode.EndOfFile)
                    {
                        throw new EndOfStreamException("The DXF HEADER section ended without ENDSEC.");
                    }
                    this.ReadNextHeaderTag();
                    continue;
                }
                if (this.chunk.Code != 9)
                {
                    this.ReadNextHeaderTag();
                    continue;
                }

                string varName = this.chunk.ReadString();
                double julian;
                this.ReadNextHeaderTag();

                switch (varName.ToUpperInvariant())
                {
                    case HeaderVariableCode.AcadVer:
                        string version = this.chunk.ReadString();
                        DxfVersion acadVer = StringEnum<DxfVersion>.Parse(version, StringComparison.OrdinalIgnoreCase);
                        if (acadVer < DxfVersion.AutoCad2000)
                        {
                            throw new NotSupportedException("Only AutoCad2000 and higher DXF versions are supported.");
                        }
                        this.doc.DrawingVariables.AcadVer = acadVer;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.HandleSeed:
                        string handleSeed = this.chunk.ReadHex();
                        this.doc.DrawingVariables.HandleSeed = handleSeed;
                        this.hasHandleSeed = true;
                        if (ulong.TryParse(handleSeed, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out ulong seed) &&
                            seed > 0 && seed < (ulong) long.MaxValue - 1)
                        {
                            this.doc.NumHandles = (long) seed;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.Angbase:
                        this.doc.DrawingVariables.Angbase = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.Angdir:
                        this.doc.DrawingVariables.Angdir = (AngleDirection) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.AttMode:
                        this.doc.DrawingVariables.AttMode = (AttMode) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.AUnits:
                        this.doc.DrawingVariables.AUnits = (AngleUnitType) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.AUprec:
                        short auprec = this.chunk.ReadShort();
                        if (auprec < 0 || auprec > 8)
                        {
                            auprec = 0;
                        }
                        this.doc.DrawingVariables.AUprec = auprec;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CeColor:
                        this.doc.DrawingVariables.CeColor = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CeLtScale:
                        double celtscale = this.chunk.ReadDouble();
                        if (celtscale > 0.0)
                        {
                            this.doc.DrawingVariables.CeLtScale = celtscale;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CeLtype:
                        string ceLtype = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!string.IsNullOrEmpty(ceLtype))
                        {
                            this.doc.DrawingVariables.CeLtype = ceLtype;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CeLweight:
                        this.doc.DrawingVariables.CeLweight = (Lineweight) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CLayer:
                        string cLayer = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!string.IsNullOrEmpty(cLayer))
                        {
                            this.doc.DrawingVariables.CLayer = cLayer;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CMLJust:
                        this.doc.DrawingVariables.CMLJust = (MLineJustification) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CMLScale:
                        this.doc.DrawingVariables.CMLScale = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.CMLStyle:
                        string mLineStyleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!string.IsNullOrEmpty(mLineStyleName))
                        {
                            this.doc.DrawingVariables.CMLStyle = mLineStyleName;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.DimStyle:
                        string dimStyleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!string.IsNullOrEmpty(dimStyleName))
                        {
                            this.doc.DrawingVariables.DimStyle = dimStyleName;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TextSize:
                        double size = this.chunk.ReadDouble();
                        if (size > 0.0)
                        {
                            this.doc.DrawingVariables.TextSize = size;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TextStyle:
                        string textStyleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!string.IsNullOrEmpty(textStyleName))
                        {
                            this.doc.DrawingVariables.TextStyle = textStyleName;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.LastSavedBy:
                        this.doc.DrawingVariables.LastSavedBy = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.LUnits:
                        this.doc.DrawingVariables.LUnits = (LinearUnitType) this.chunk.ReadShort();
                        if (hasInsUnits)
                        {
                            this.doc.DrawingVariables.InsUnits = headerInsUnits;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.LUprec:
                        short luprec = this.chunk.ReadShort();
                        if (luprec < 0 || luprec > 8)
                        {
                            luprec = 4;
                        }
                        this.doc.DrawingVariables.LUprec = luprec;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.DwgCodePage:
                        this.doc.DrawingVariables.DwgCodePage = this.chunk.ReadString();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.Extnames:
                        this.doc.DrawingVariables.Extnames = this.chunk.ReadBool();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.InsBase:
                        this.doc.DrawingVariables.InsBase = this.ReadHeaderVector();
                        break;
                    case HeaderVariableCode.InsUnits:
                        headerInsUnits = (DrawingUnits) this.chunk.ReadShort();
                        hasInsUnits = true;
                        this.doc.DrawingVariables.InsUnits = headerInsUnits;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.LtScale:
                        double ltscale = this.chunk.ReadDouble();
                        if (ltscale > 0.0)
                        {
                            this.doc.DrawingVariables.LtScale = ltscale;
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.LwDisplay:
                        this.doc.DrawingVariables.LwDisplay = this.chunk.ReadBool();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.MirrText:
                        short mirrText = this.chunk.ReadShort();
                        this.doc.DrawingVariables.MirrText = mirrText != 0;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.PdMode:
                        this.doc.DrawingVariables.PdMode = (PointShape) this.chunk.ReadShort();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.PdSize:
                        this.doc.DrawingVariables.PdSize = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.PLineGen:
                        this.doc.DrawingVariables.PLineGen = this.chunk.ReadShort() == 0 ? (short) 0 : (short) 1;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.PsLtScale:
                        this.doc.DrawingVariables.PsLtScale = this.chunk.ReadShort() == 0 ? (short) 0 : (short) 1;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.SplineSegs:
                        short splineSegs = this.chunk.ReadShort();
                        if (splineSegs != 0)
                        {
                            // only positive values are supported
                            this.doc.DrawingVariables.SplineSegs = splineSegs == short.MinValue ? short.MaxValue : Math.Abs(splineSegs);
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.SurfU:
                        short surfU = this.chunk.ReadShort();
                        if (surfU < 2 || surfU > 200)
                        {
                            surfU = 6;
                        }
                        this.doc.DrawingVariables.SurfU = surfU;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.SurfV:
                        short surfV = this.chunk.ReadShort();
                        if (surfV < 2 || surfV > 200)
                        {
                            surfV = 6;
                        }
                        this.doc.DrawingVariables.SurfV = surfV;
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TdCreate:
                        julian = this.chunk.ReadDouble();
                        if (julian < DrawingTime.MinimumJulianDate || julian >= DrawingTime.MaximumJulianDateExclusive)
                        {
                            this.doc.DrawingVariables.TdCreate = DateTime.Now;
                        }
                        else
                        {
                            this.doc.DrawingVariables.TdCreate = DrawingTime.FromJulianCalendar(julian);
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TduCreate:
                        julian = this.chunk.ReadDouble();
                        if (julian < DrawingTime.MinimumJulianDate || julian >= DrawingTime.MaximumJulianDateExclusive)
                        {
                            this.doc.DrawingVariables.TduCreate = DateTime.Now;
                        }
                        else
                        {
                            this.doc.DrawingVariables.TduCreate = DrawingTime.FromJulianCalendar(julian);
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TdUpdate:
                        julian = this.chunk.ReadDouble();
                        if (julian < DrawingTime.MinimumJulianDate || julian >= DrawingTime.MaximumJulianDateExclusive)
                        {
                            this.doc.DrawingVariables.TdUpdate = DateTime.Now;
                        }
                        else
                        {
                            this.doc.DrawingVariables.TdUpdate = DrawingTime.FromJulianCalendar(julian);
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TduUpdate:
                        julian = this.chunk.ReadDouble();
                        if (julian < DrawingTime.MinimumJulianDate || julian >= DrawingTime.MaximumJulianDateExclusive)
                        {
                            this.doc.DrawingVariables.TduUpdate = DateTime.Now;
                        }
                        else
                        {
                            this.doc.DrawingVariables.TduUpdate = DrawingTime.FromJulianCalendar(julian);
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.TdinDwg:
                        double elapsed = this.chunk.ReadDouble();
                        if (double.IsNaN(elapsed) || double.IsInfinity(elapsed) || elapsed < 0 || elapsed >= TimeSpan.MaxValue.TotalDays)
                        {
                            this.doc.DrawingVariables.TdinDwg = TimeSpan.Zero;
                        }
                        else
                        {
                            try
                            {
                                this.doc.DrawingVariables.TdinDwg = DrawingTime.EditingTime(elapsed);
                            }
                            catch (Exception ex) when (ex is OverflowException || ex is ArgumentOutOfRangeException)
                            {
                                this.doc.DrawingVariables.TdinDwg = TimeSpan.Zero;
                            }
                        }
                        this.ReadNextHeaderTag();
                        break;
                    case HeaderVariableCode.UcsOrg:
                        ucsOrg = this.ReadHeaderVector();
                        break;
                    case HeaderVariableCode.UcsXDir:
                        ucsXDir = this.ReadHeaderVector();
                        break;
                    case HeaderVariableCode.UcsYDir:
                        ucsYDir = this.ReadHeaderVector();
                        break;
                    case "$DIMTSZ":
                    case "$DIMTVP":
                    case "$DIMUPT":
                        var storedDimensionVariable = new HeaderVariable(varName, this.chunk.Code, this.chunk.Value);
                        DxfWriter.ValidateStoredDimensionHeader(storedDimensionVariable);
                        this.doc.DrawingVariables.RemoveCustomVariable(varName);
                        this.doc.DrawingVariables.AddCustomVariable(storedDimensionVariable);
                        this.ReadNextHeaderTag();
                        break;
                    default:

                        // avoid reading the header variables related with the current dimension style
                        // avoid reading the $ACADMAINTVER variable the official DXF documentation says "Maintenance version number (should be ignored)"
                        // avoid reading the $INTERFEREOBJVS and $INTERFEREVPVS variables, they are related to the visual style information that netDxf does not support
                        // and if present in a saved DXF file they, somehow, interfere with the copying to the clipboard inside AutoCAD
                        if ((varName.StartsWith("$DIM", StringComparison.InvariantCultureIgnoreCase) &&
                             !varName.Equals("$DIMASSOC", StringComparison.InvariantCultureIgnoreCase)) ||
                            varName.Equals("$ACADMAINTVER", StringComparison.InvariantCultureIgnoreCase) ||
                            varName.Equals("$INTERFEREOBJVS", StringComparison.InvariantCultureIgnoreCase) ||
                            varName.Equals("$INTERFEREVPVS", StringComparison.InvariantCultureIgnoreCase))
                        {
                            // some header variables have more than one entry
                            while (this.chunk.Code != 0 && this.chunk.Code != 9)
                            {
                                this.ReadNextHeaderTag();
                            }
                        }
                        else 
                        {
                            if (this.chunk.Code == 0 || this.chunk.Code == 9)
                            {
                                break;
                            }
                            // not recognized header variables will be added to the custom list
                            HeaderVariable variable;
                            if (this.chunk.Code == 10)
                            {
                                double x = this.chunk.ReadDouble();
                                this.ReadNextHeaderTag();
                                if (this.chunk.Code == 20)
                                {
                                    double y = this.chunk.ReadDouble();
                                    this.ReadNextHeaderTag();
                                    // the code 30 might not exist
                                    if (this.chunk.Code == 30)
                                    {
                                        double z = this.chunk.ReadDouble();
                                        this.ReadNextHeaderTag();
                                        variable = new HeaderVariable(varName, 30, new Vector3(x, y, z));
                                    }
                                    else
                                    {
                                        variable = new HeaderVariable(varName, 20, new Vector2(x, y));
                                    }
                                }
                                else
                                {
                                    variable = new HeaderVariable(varName, 10, x);
                                }
                                while (this.chunk.Code != 0 && this.chunk.Code != 9)
                                {
                                    this.ReadNextHeaderTag();
                                }
                            }
                            else
                            {
                                object value = this.chunk.Value;
                                if (value is string text)
                                {
                                    value = this.DecodeEncodedNonAsciiCharacters(text);
                                }
                                variable = new HeaderVariable(varName, this.chunk.Code, value);
                                this.ReadNextHeaderTag();
                                while (this.chunk.Code != 0 && this.chunk.Code != 9)
                                {
                                    this.ReadNextHeaderTag();
                                }
                            }

                            //avoid duplicate custom header variables
                            if (this.doc.DrawingVariables.ContainsCustomVariable(varName))
                            {
                                this.doc.DrawingVariables.RemoveCustomVariable(varName);
                            }

                            this.doc.DrawingVariables.AddCustomVariable(variable);
                        }

                        break;
                }
            }

            if (Vector3.Equals(Vector3.Zero, ucsXDir, 0.0) ||
                Vector3.Equals(Vector3.Zero, ucsYDir, 0.0) ||
                !Vector3.ArePerpendicular(ucsXDir, ucsYDir))
            {
                ucsXDir = Vector3.UnitX;
                ucsYDir = Vector3.UnitY;
            }
            this.doc.DrawingVariables.CurrentUCS = new UCS("Unnamed", ucsOrg, ucsXDir, ucsYDir);
        }

        private Vector3 ReadHeaderVector()
        {
            Vector3 pos = Vector3.Zero;

            while (this.chunk.Code != 0 && this.chunk.Code != 9)
            {
                switch (this.chunk.Code)
                {
                    case 10:
                        pos.X = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    case 20:
                        pos.Y = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    case 30:
                        pos.Z = this.chunk.ReadDouble();
                        this.ReadNextHeaderTag();
                        break;
                    default:
                        throw new Exception("Invalid code in vector header variable.");
                }
            }
            return pos;
        }

        private void ReadNextHeaderTag()
        {
            // Group 999 comments are transport records, not HEADER values or boundaries.
            // Keep this policy local to semantic HEADER parsing; the low-level reader
            // still exposes comments to consumers that need the original tag stream.
            do
            {
                this.chunk.Next();
            } while (this.chunk.Code == 999);
        }

        private void ReadClasses()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.ClassesSection);

            this.ReadClassDefinitions();
        }

        private void ReadTables()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.TablesSection);

            this.chunk.Next();
            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSection))
            {
                if (this.chunk.Code != 0)
                {
                    this.chunk.Next();
                    continue;
                }
                this.ReadTable();
            }

            this.EnsureTableCollections();

            // post process complex linetypes
            foreach (KeyValuePair<LinetypeSegment, string> pair in this.linetypeSegmentStyleHandles)
            {
                switch (pair.Key.Type)
                {
                    case LinetypeSegmentType.Shape:
                        if (this.doc.GetObjectByHandle(pair.Value) is ShapeStyle shape)
                        {
                            ((LinetypeShapeSegment) pair.Key).Style = shape;
                        }
                        break;
                    case LinetypeSegmentType.Text:
                        if (this.doc.GetObjectByHandle(pair.Value) is TextStyle style)
                        {
                            ((LinetypeTextSegment) pair.Key).Style = style;
                        }
                        break;
                }
            }

            foreach (KeyValuePair<LinetypeShapeSegment, short> pair in this.linetypeShapeSegmentToNumber)
            {
                // The numeric identifier is the authored DXF value, not a disposable lookup hint.
                // A missing local SHX resource must not delete this segment or change the pattern period.
                pair.Key.ShapeNumber = pair.Value;
                string name = pair.Key.Style.ShapeName(pair.Value);
                if (!string.IsNullOrEmpty(name)) pair.Key.Name = name;
            }

            // Add the pending complex line types once, including unresolved resource references.
            foreach (Linetype complexLinetype in this.complexLinetypes)
                this.doc.Linetypes.Add(complexLinetype, false);

            // now that the linetype and text style lists are fully initialized we can add the layers and dimension styles
            foreach (Layer layer in this.layers)
            {
                this.doc.Layers.Add(layer, false);
            }
            foreach (DimensionStyle dimStyle in this.dimensionStyles)
            {
                this.doc.DimensionStyles.Add(dimStyle, false);
            }

            // post process extended data information for table collections
            foreach (KeyValuePair<DxfObject, List<XData>> pair in this.tableXData)
            {
                DxfObject table = pair.Key;
                table.XData.AddRange(pair.Value);
            }

            //post process table entries XData
            foreach (KeyValuePair<DxfObject, List<XData>> pair in this.tableEntryXData)
            {
                if (pair.Key is ApplicationRegistry appReg)
                {
                    ApplicationRegistry existing = this.doc.ApplicationRegistries[appReg.Name];
                    if (existing != null)
                    {
                        existing.XData.AddRange(pair.Value);
                    }
                }
                else
                {
                    pair.Key.XData.AddRange(pair.Value);
                }

                if (pair.Key is Layer layer)
                {
                    // read the layer description from the extended data
                    if (layer.XData.TryGetValue("AcAecLayerStandard", out XData xDataDescription))
                    {
                        // there should be two entries the second holds the description value, the last 1000 code will be used
                        foreach (XDataRecord record in xDataDescription.XDataRecord)
                        {
                            if (record.Code == XDataCode.String)
                            {
                                layer.Description = (string) record.Value;
                            }
                        }
                    }

                    // read the layer transparency from the extended data
                    if (layer.XData.TryGetValue("AcCmTransparency", out XData xDataTransparency))
                    {
                        // there should be only one entry with the transparency value, the last 1071 code will be used
                        foreach (XDataRecord record in xDataTransparency.XDataRecord)
                        {
                            if (record.Code == XDataCode.Int32)
                            {
                                layer.Transparency = Transparency.FromAlphaValue((int) record.Value);
                            }
                        }
                    }
                }
            }
        }

        private void ReadBlocks()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.BlocksSection);

            // the blocks list will be added to the document after reading the blocks section to handle possible nested insert cases.
            Dictionary<string, Block> blocks = new Dictionary<string, Block>(StringComparer.OrdinalIgnoreCase);

            this.chunk.Next();
            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSection))
            {
                if (this.chunk.Code != 0)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.ReadString())
                {
                    case DxfObjectCode.BeginBlock:
                        Block block = this.ReadBlock();
                        if (block != null && !blocks.ContainsKey(block.Name))
                        {
                            blocks.Add(block.Name, block);
                        }
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // post process the possible nested blocks,
            // in nested blocks (blocks that contains Insert entities) the block definition might be defined AFTER the insert that references them
            foreach (KeyValuePair<Insert, string> pair in this.nestedInserts)
            {
                Insert insert = pair.Key;
                if (string.IsNullOrEmpty(pair.Value))
                {
                    continue;
                }
                if (!blocks.TryGetValue(pair.Value, out Block nestedBlock))
                {
                    if (!this.doc.Blocks.TryGetValue(pair.Value, out nestedBlock))
                    {
                        nestedBlock = new Block(pair.Value, null, null, false);
                        blocks.Add(nestedBlock.Name, nestedBlock);
                    }
                }
                insert.Block = nestedBlock;
                foreach (Attribute att in insert.Attributes)
                {
                    // attribute definitions might be null if an INSERT entity attribute has not been defined in the block
                    if (insert.Block.AttributeDefinitions.TryGetValue(att.Tag, out AttributeDefinition attDef))
                    {
                        att.Definition = attDef;
                    }
                    att.Owner = insert;
                }
                // in the case the insert belongs to a *PaperSpace# the insert owner has not been assigned yet,
                // in this case the owner units are the document units and will be assigned at the end with the rest of the entities 
                if (insert.Owner != null)
                {
                    // apply the units scale to the insertion scale (this is for nested blocks)
                    double scale = UnitHelper.ConversionFactor(insert.Owner.Record.Units, insert.Block.Record.Units);
                    insert.RestoreScale(insert.Scale * scale);
                }
            }
            foreach (KeyValuePair<Dimension, string> pair in this.nestedDimensions)
            {
                Dimension dim = pair.Key;
                if (pair.Value == null) continue;
                if (blocks.TryGetValue(pair.Value, out Block block))
                {
                    dim.Block = block;
                }
            }

            // add the blocks to the document
            // the block entities will not be added to the document at this point
            // entities like MLine and Image require information that is defined AFTER the block section,
            // this is the case of the MLineStyle and ImageDefinition that are described in the objects section
            foreach (Block block in blocks.Values)
            {
                this.doc.Blocks.Add(block, false);
            }
        }

        private void ReadEntities()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.EntitiesSection);

            this.chunk.Next();
            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSection))
            {
                if (this.chunk.Code != 0)
                {
                    this.chunk.Next();
                    continue;
                }
                this.ReadEntity(false);
            }
        }

        private void ReadObjects()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.ObjectsSection);

            DictionaryObject firstDictionary = null;
            bool hasRootDictionary = false;
            List<Action> deferredObjectResolutions = new List<Action>();

            this.chunk.Next();
            while (!(this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSection))
            {
                if (this.chunk.Code != 0)
                {
                    this.chunk.Next();
                    continue;
                }
                SourceRecordIdentity source = this.CurrentSourceRecord;
                switch (this.chunk.ReadString())
                {
                    case "ACDBDICTIONARYWDFLT":
                    case DxfObjectCode.Dictionary:
                        DictionaryObject dictionary = this.ReadDictionaryDatabaseRecord(out string dictOwner);
                        if (!string.IsNullOrEmpty(dictionary.Handle) && !this.dictionaries.ContainsKey(dictionary.Handle))
                        {
                            this.dictionaries.Add(dictionary.Handle, dictionary);
                        }
                        if (firstDictionary == null)
                        {
                            firstDictionary = dictionary;
                        }
                        // Prefer the root dictionary whose owner handle is "0" (or omitted); fall back to the first dictionary after the loop.
                        if (!hasRootDictionary && (string.IsNullOrEmpty(dictOwner) || dictOwner == "0"))
                        {
                            hasRootDictionary = true;
                            this.namedDictionary = dictionary;
                            if (this.doc.Layouts == null)
                            {
                                this.CreateObjectCollection(dictionary);
                            }
                            else
                            {
                                this.UpdateObjectCollectionHandles(dictionary);
                            }
                        }
                        break;
                    case DxfObjectCode.RasterVariables:
                        RasterVariables rasterVariables = this.ReadRasterVariables();
                        this.RecordSourceObject(rasterVariables, source);
                        this.doc.RasterVariables = rasterVariables;
                        break;
                    case DxfObjectCode.ImageDef:
                        deferredObjectResolutions.Add(this.ReadImageDefinitionDeferred(source));
                        break;
                    case DxfObjectCode.ImageDefReactor:
                        // this information is not needed
                        ImageDefinitionReactor reactor = this.ReadImageDefReactor();
                        this.managedReactorHandles.Add(reactor.Handle);
                        break;
                    case DxfObjectCode.MLineStyle:
                        if (this.doc.Layouts == null) this.CreateObjectCollection(firstDictionary ?? new DictionaryObject(null));
                        MLineStyle style = this.ReadMLineStyle();
                        this.RecordSourceObject(style, source);
                        if (style != null)
                        {
                            this.doc.MlineStyles.Add(style, false);
                        }
                        break;
                    case DxfObjectCode.Group:
                        deferredObjectResolutions.Add(this.ReadGroupDeferred(source));
                        break;
                    case DxfObjectCode.Layout:
                        if (this.doc.Layouts == null) this.CreateObjectCollection(firstDictionary ?? new DictionaryObject(null));
                        Layout layout = this.ReadLayout();
                        this.RecordSourceObject(layout, source);
                        if (layout == null)
                        {
                            break;
                        }
                        if (layout.AssociatedBlock == null)
                        {
                            this.orphanLayouts.Add(layout);
                        }
                        else
                        {
                            this.doc.Layouts.Add(layout, false);
                        }
                        break;
                    case DxfObjectCode.UnderlayDgnDefinition:
                        deferredObjectResolutions.Add(this.ReadUnderlayDefinitionDeferred(UnderlayType.DGN, source));
                        break;
                    case DxfObjectCode.UnderlayDwfDefinition:
                        deferredObjectResolutions.Add(this.ReadUnderlayDefinitionDeferred(UnderlayType.DWF, source));
                        break;
                    case DxfObjectCode.UnderlayPdfDefinition:
                        deferredObjectResolutions.Add(this.ReadUnderlayDefinitionDeferred(UnderlayType.PDF, source));
                        break;
                    case DxfObjectCode.XRecord:
                        XRecord xRecord = this.ReadXRecordDatabaseRecord();
                        // Private opaque XRECORDs remain in the object database without a layer-state projection.
                        if (xRecord != null && !string.IsNullOrEmpty(xRecord.Handle) && !this.xRecords.ContainsKey(xRecord.Handle))
                        {
                            this.xRecords.Add(xRecord.Handle, xRecord);
                        }
                        break;
                    default:
                        this.ReadDatabaseRecord();
                        break;
                }
            }

            if (this.namedDictionary == null && firstDictionary != null)
            {
                this.namedDictionary = firstDictionary;
                if (this.doc.Layouts == null)
                {
                    this.CreateObjectCollection(firstDictionary);
                }
                else
                {
                    this.UpdateObjectCollectionHandles(firstDictionary);
                }
            }

            this.EnsureObjectCollections();

            foreach (Action resolveObject in deferredObjectResolutions)
            {
                resolveObject();
            }

            this.BuildLayerStateManager();

            // this will try to fix problems with layouts and model/paper space blocks
            // nothing of this is be necessary in a well formed DXF
            this.AdvanceSyntheticHandleSeed();
            this.RelinkOrphanLayouts();

            // assign XData to collections
            foreach (KeyValuePair<string, DictionaryObject> dictionary in this.dictionaries)
            {
                DxfObject table = this.doc.GetObjectByHandle(dictionary.Key);
                if (table != null)
                {
                    table.XData.AddRange(dictionary.Value.XData.Values);
                }

            }
        }

        private void ReadThumbnailImage()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.ThumbnailImageSection);
            this.doc.ThumbnailImage = DxfThumbnailImage.Read(this.chunk);
        }

        private void ReadAcdsData()
        {
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.AcdsDataSection);

            while (!(this.chunk.Code == 0 && (this.chunk.ReadString() == DxfObjectCode.EndSection || this.chunk.ReadString() == DxfObjectCode.EndOfFile)))
            {
                if (this.chunk.Code == 0) this.hasDiscardedAcdsData = true;
                //read the ACDSSCHEMA and ACDSRECORD, multiple entries
                do
                {
                    this.chunk.Next();
                } while (this.chunk.Code != 0);
            }
        }

        #endregion

        #region table methods

        private void ReadTable()
        {
            SourceRecordIdentity source = this.CurrentSourceRecord;
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.Table);
            List<XData> xData = new List<XData>();
            string handle = null;
            this.chunk.Next();
            string tableName = this.chunk.ReadString();
            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 330:
                        // owner should be always, 0 handle of the document.
                        this.chunk.Next();
                        break;
                    case 102:
                        string dictHandle = this.ReadExtensionDictionaryGroup();
                        if (string.Equals(tableName, DxfObjectCode.LayerTable))
                        {
                            this.layerStateManagerDictionaryHandle = dictHandle;
                        }
                        if (this.chunk.Code != 0) this.chunk.Next();
                        break;
                    case 100:
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // create collection
            switch (tableName)
            {
                case DxfObjectCode.ApplicationIdTable:
                    this.doc.ApplicationRegistries = new ApplicationRegistries(this.doc, handle);
                    this.RecordSourceObject(this.doc.ApplicationRegistries, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.ApplicationRegistries, xData);
                    }
                    break;
                case DxfObjectCode.BlockRecordTable:
                    this.doc.Blocks = new BlockRecords(this.doc, handle);
                    this.RecordSourceObject(this.doc.Blocks, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.Blocks, xData);
                    }
                    break;
                case DxfObjectCode.DimensionStyleTable:
                    this.doc.DimensionStyles = new DimensionStyles(this.doc, handle);
                    this.RecordSourceObject(this.doc.DimensionStyles, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.DimensionStyles, xData);
                    }
                    break;
                case DxfObjectCode.LayerTable:
                    this.doc.Layers = new Layers(this.doc, handle);
                    this.RecordSourceObject(this.doc.Layers, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.Layers, xData);
                    }
                    break;
                case DxfObjectCode.LinetypeTable:
                    this.doc.Linetypes = new Linetypes(this.doc, handle);
                    this.RecordSourceObject(this.doc.Linetypes, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.Linetypes, xData);
                    }
                    break;
                case DxfObjectCode.TextStyleTable:
                    this.doc.TextStyles = new TextStyles(this.doc, handle);
                    this.RecordSourceObject(this.doc.TextStyles, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.TextStyles, xData);
                    }
                    this.doc.ShapeStyles = new ShapeStyles(this.doc);
                    break;
                case DxfObjectCode.UcsTable:
                    this.doc.UCSs = new UCSs(this.doc, handle);
                    this.RecordSourceObject(this.doc.UCSs, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.UCSs, xData);
                    }
                    break;
                case DxfObjectCode.ViewTable:
                    this.doc.Views = new Views(this.doc, handle);
                    this.RecordSourceObject(this.doc.Views, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.Views, xData);
                    }
                    break;
                case DxfObjectCode.VportTable:
                    this.doc.VPorts = new VPorts(this.doc, handle, false);
                    this.RecordSourceObject(this.doc.VPorts, source);
                    if (xData.Count > 0)
                    {
                        this.tableXData.Add(this.doc.VPorts, xData);
                    }
                    break;
                default:
                    throw new Exception(string.Format("Unknown Table name {0} at position {1}", tableName, this.chunk.CurrentPosition));
            }

            // read table entries
            while (this.chunk.ReadString() != DxfObjectCode.EndTable)
            {
                this.ReadTableEntry();
            }
            if (tableName == DxfObjectCode.VportTable) this.doc.VPorts.EnsureActive();

            this.chunk.Next();
        }

        private void ReadTableEntry()
        {
            while (this.chunk.Code == 0 &&
                   this.chunk.ReadString() != DxfObjectCode.EndTable &&
                   this.chunk.ReadString() != DxfObjectCode.EndSection &&
                   this.chunk.ReadString() != DxfObjectCode.EndOfFile)
            {
                string dxfCode = this.chunk.ReadString();
                string handle = null;
                SourceRecordIdentity source = this.CurrentSourceRecord;
                this.chunk.Next();
                // table entry common codes
                while (this.chunk.Code != 100 && this.chunk.Code != 0)
                {
                    switch (this.chunk.Code)
                    {
                        case 5:
                            handle = this.chunk.ReadHex();
                            this.chunk.Next();
                            break;
                        case 105:
                            // this handle code is specific of dimension styles
                            handle = this.chunk.ReadHex();
                            this.chunk.Next();
                            break;
                        case 330:
                            //string owner = this.chunk.ReadHandle(); // owner should be, always, the handle of the list to which the entry belongs.
                            this.chunk.Next();
                            break;
                        case 102:
                            this.ReadExtensionDictionaryGroup();
                            if (this.chunk.Code != 0) this.chunk.Next();
                            break;
                        default:
                            this.chunk.Next();
                            break;
                    }
                }

                if (this.chunk.Code == 0)
                {
                    continue;
                }

                bool prevCode5 = this.chunk.Code5IsString;
                if (dxfCode == DxfObjectCode.DimensionStyleTable)
                {
                    this.chunk.Code5IsString = true;
                }

                try
                {
                    this.chunk.Next();
                    if (this.chunk.Code == 0)
                    {
                        continue;
                    }

                    switch (dxfCode)
                    {
                        case DxfObjectCode.ApplicationIdTable:
                            ApplicationRegistry appReg = this.ReadApplicationId();
                            if (appReg != null)
                            {
                                appReg.Handle = handle;
                                this.RecordSourceObject(appReg, source);
                                this.doc.ApplicationRegistries.Add(appReg, false);
                            }
                            break;
                        case DxfObjectCode.BlockRecordTable:
                            BlockRecord record = this.ReadBlockRecord();
                            if (record != null)
                            {
                                record.Handle = handle;
                                this.RecordSourceObject(record, source);
                                if (!this.blockRecords.ContainsKey(record.Name))
                                {
                                    this.blockRecords.Add(record.Name, record);
                                }
                            }
                            break;
                        case DxfObjectCode.DimensionStyleTable:
                            DimensionStyle dimStyle = this.ReadDimensionStyle();
                            if (dimStyle != null)
                            {
                                dimStyle.Handle = handle;
                                this.RecordSourceObject(dimStyle, source);
                                this.dimensionStyles.Add(dimStyle);
                            }
                            break;
                        case DxfObjectCode.LayerTable:
                            Layer layer = this.ReadLayer();
                            if (layer != null)
                            {
                                layer.Handle = handle;
                                this.RecordSourceObject(layer, source);
                                this.layers.Add(layer);
                            }
                            break;
                        case DxfObjectCode.LinetypeTable:
                            Linetype linetype = this.ReadLinetype(out bool isComplex);
                            if (linetype != null)
                            {
                                linetype.Handle = handle;
                                this.RecordSourceObject(linetype, source);
                                // complex linetypes will be added after reading the style table
                                // they depend on TextStyles and/or ShapeStyles
                                if (isComplex)
                                {
                                    this.complexLinetypes.Add(linetype);
                                }
                                else
                                {
                                    this.doc.Linetypes.Add(linetype, false);
                                }
                            }
                            break;
                        case DxfObjectCode.TextStyleTable:
                            // the DXF stores text and shape definitions in the same table
                            DxfObject style = this.ReadTextStyle();
                            if (style != null)
                            {
                                style.Handle = handle;
                                this.RecordSourceObject(style, source);
                                if (style is TextStyle textStyle)
                                {
                                    this.doc.TextStyles.Add(textStyle, false);
                                }
                                else
                                {
                                    this.doc.ShapeStyles.Add(style as ShapeStyle, false);
                                }
                            }
                            break;
                        case DxfObjectCode.UcsTable:
                            UCS ucs = this.ReadUCS();
                            if (ucs != null)
                            {
                                ucs.Handle = handle;
                                this.RecordSourceObject(ucs, source);
                                this.doc.UCSs.Add(ucs, false);
                            }
                            break;
                        case DxfObjectCode.ViewTable:
                            View view = this.ReadView();
                            if (view != null)
                            {
                                view.Handle = handle;
                                this.RecordSourceObject(view, source);
                                this.doc.Views.Add(view, false);
                            }
                            break;
                        case DxfObjectCode.VportTable:
                            VPort vport = this.ReadVPort();
                            vport.Handle = handle;
                            this.RecordSourceObject(vport, source);
                            this.doc.VPorts.AddRecord(vport, false);
                            break;
                        default:
                            this.ReadUnknowData();
                            return;
                    }
                }
                finally
                {
                    this.chunk.Code5IsString = prevCode5;
                }
            }
        }

        private ApplicationRegistry ReadApplicationId()
        {

            string appId = string.Empty;
            List<XData> xData = new List<XData>();
            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 2:
                        appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 1001:
                        string id = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(id));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!TableObject.IsValidName(appId))
            {
                return null;
            }

            ApplicationRegistry applicationRegistry = new ApplicationRegistry(appId, false);
            if(xData.Count>0) this.tableEntryXData.Add(applicationRegistry, xData);
            return applicationRegistry;
        }

        private BlockRecord ReadBlockRecord()
        {

            string name = string.Empty;
            DrawingUnits units = DrawingUnits.Unitless;
            bool hasNativeUnits = false;
            bool allowExploding = true;
            bool scaleUniformly = false;
            List<XData> xData = new List<XData>();
            string pointerToLayout = string.Empty;
            MemoryStream previewIconStream = null;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        units = (DrawingUnits) this.chunk.ReadShort();
                        hasNativeUnits = true;
                        this.chunk.Next();
                        break;
                    case 102:
                        if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        break;
                    case 280:
                        allowExploding = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 281:
                        scaleUniformly = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 310:
                        byte[] iconChunk = this.chunk.ReadBytes();
                        if (iconChunk != null && iconChunk.Length > 0)
                        {
                            if (previewIconStream == null)
                            {
                                previewIconStream = new MemoryStream();
                            }
                            previewIconStream.Write(iconChunk, 0, iconChunk.Length);
                        }
                        this.chunk.Next();
                        break;
                    case 340:
                        pointerToLayout = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (string.IsNullOrEmpty(name))
            {
                return null;
            }

            // we need to check for generated blocks by dimensions, even if the dimension was deleted the block might persist in the drawing.
            this.CheckDimBlockName(name);

            BlockRecord record = new BlockRecord(name)
            {
                Units = units,
                AllowExploding = allowExploding,
                ScaleUniformly = scaleUniformly,
                PreviewIcon = previewIconStream != null && previewIconStream.Length > 0 ? previewIconStream.ToArray() : null
            };

            if (xData.Count > 0) this.tableEntryXData.Add(record, xData);

            // XData is attached later. Read the parsed source, not the empty record dictionary.
            // An explicit native field is authoritative; legacy units fill only an absent field.
            if (!hasNativeUnits)
            {
                XData designCenterData = xData.Find(data => string.Equals(data.ApplicationRegistry.Name,
                    ApplicationRegistry.DefaultName, StringComparison.OrdinalIgnoreCase));
                if (designCenterData != null)
                {
                    short? legacyUnits = BlockRecordXData.ReadUnits(designCenterData.XDataRecord);
                    if (legacyUnits.HasValue) record.Units = (DrawingUnits)legacyUnits.Value;
                }
            }

            if (!string.IsNullOrEmpty(pointerToLayout) && pointerToLayout != "0" && !this.blockRecordPointerToLayout.ContainsKey(pointerToLayout))
            {
                this.blockRecordPointerToLayout.Add(pointerToLayout, record);
            }

            return record;
        }

        private static Encoding ResolveLegacyCodePageEncoding(string dwgCodePage)
        {
            DxfCodePageHelper.EnsureCodePagesRegistered();

            if (string.IsNullOrWhiteSpace(dwgCodePage))
            {
                return Encoding.GetEncoding(Encoding.ASCII.WindowsCodePage);
            }

            string trimmed = dwgCodePage.Trim();
            int codepage;
            bool parsed = DxfCodePageHelper.TryResolveCodePage(trimmed, out codepage);
            if (!parsed)
            {
                int underscore = trimmed.IndexOf('_');
                parsed = underscore >= 0 &&
                         int.TryParse(trimmed.Substring(underscore + 1), NumberStyles.Integer, CultureInfo.InvariantCulture, out codepage);
            }

            if (parsed && codepage > 0)
            {
                try
                {
                    return Encoding.GetEncoding(codepage);
                }
                catch
                {
                    // Fall back to default ASCII/Windows code page if unsupported on host platform.
                }
            }

            return Encoding.GetEncoding(Encoding.ASCII.WindowsCodePage);
        }

        private DimensionStyle ReadDimensionStyle()
        {

            DimensionStyle defaultDim = DimensionStyle.Default;
            string name = string.Empty;
            List<XData> xData = new List<XData>();

            // dimension lines
            AciColor dimclrd = defaultDim.DimLineColor;
            string dimltype = string.Empty; // handle for post processing
            Lineweight dimlwd = defaultDim.DimLineLineweight;
            bool dimsd1 = defaultDim.DimLine1Off;
            bool dimsd2 = defaultDim.DimLine2Off;
            double dimdle = defaultDim.DimLineExtend;
            double dimdli = defaultDim.DimBaselineSpacing;

            // extension lines
            AciColor dimclre = defaultDim.ExtLineColor;
            string dimltex1 = string.Empty; // handle for post processing
            string dimltex2 = string.Empty; // handle for post processing
            Lineweight dimlwe = defaultDim.ExtLineLineweight;
            bool dimse1 = defaultDim.ExtLine1Off;
            bool dimse2 = defaultDim.ExtLine2Off;
            double dimexo = defaultDim.ExtLineOffset;
            double dimexe = defaultDim.ExtLineExtend;
            bool dimfxlon = defaultDim.ExtLineFixed;
            double dimfxl = defaultDim.ExtLineFixedLength;

            // symbols and arrows
            double dimasz = defaultDim.ArrowSize;
            double dimcen = defaultDim.CenterMarkSize;
            double dimtsz = defaultDim.TickSize;
            double dimtvp = defaultDim.TextVerticalPosition;
            bool dimupt = defaultDim.UserPositionedText;
            double? dimjogang = null;
            int? dimarcsym = null;
            short? dimunit = null;
            short? dimfit = null;
            bool seenTableFlags = false;
            bool seenDimtfill = false;
            bool dimsah = false;
            string dimblk = string.Empty; // handle for post processing
            string dimblk1 = string.Empty; // handle for post processing
            string dimblk2 = string.Empty; // handle for post processing
            string dimldrblk = string.Empty; // handle for post processing
                
            // text
            string dimtxsty = string.Empty; // handle for post processing
            AciColor dimclrt = defaultDim.TextColor;
            short dimtfill = 0;
            AciColor dimtfillclrt = defaultDim.TextFillColor;
            double dimtxt = defaultDim.TextHeight;
            DimensionStyleTextVerticalPlacement dimtad = DimensionStyleTextVerticalPlacement.Centered;
            DimensionStyleTextHorizontalPlacement dimjust = DimensionStyleTextHorizontalPlacement.Centered;
            double dimgap = defaultDim.TextOffset;
            bool dimtih = defaultDim.TextInsideAlign;
            bool dimtoh = defaultDim.TextOutsideAlign;
            DimensionStyleTextDirection dimtxtdirection = defaultDim.TextDirection;
            double dimtfac = defaultDim.TextFractionHeightScale;

            // fit
            bool dimtofl = defaultDim.FitDimLineForce;
            bool dimsoxd = defaultDim.FitDimLineInside;
            double dimscale = defaultDim.DimScaleOverall;
            DimensionStyleFitOptions dimatfit = defaultDim.FitOptions;
            bool dimtix = defaultDim.FitTextInside;
            DimensionStyleFitTextMove dimtmove = defaultDim.FitTextMove;

            // primary units
            short dimadec = defaultDim.AngularPrecision;
            short dimdec = defaultDim.LengthPrecision;
            char dimdsep = defaultDim.DecimalSeparator;
            double dimlfac = defaultDim.DimScaleLinear;
            LinearUnitType dimlunit = defaultDim.DimLengthUnits;
            AngleUnitType dimaunit = defaultDim.DimAngularUnits;
            FractionFormatType dimfrac = defaultDim.FractionType;
            double dimrnd = defaultDim.DimRoundoff;

            string dimpost = string.Empty;
            short dimzin = 0;
            short dimazin = 3;

            // alternate units
            DimensionStyleAlternateUnits dimensionStyleAlternateUnits = new DimensionStyleAlternateUnits();
            string dimapost = string.Empty;
            short dimaltz = 0;

            // tolerances
            DimensionStyleTolerances tolerances = new DimensionStyleTolerances();
            short dimtol = 0;
            short dimlim = 0;
            short dimtzin = 0;
            short dimalttz = 0;
            bool publicSubclass = true;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.TableRecord || marker == SubclassMarker.DimensionStyle;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 3:
                        dimpost = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 4:
                        dimapost = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 40:
                        dimscale = this.chunk.ReadDouble();
                        if (dimscale <= 0.0)
                        {
                            dimscale = defaultDim.DimScaleOverall;
                        }
                        this.chunk.Next();
                        break;
                    case 41:
                        dimasz = this.chunk.ReadDouble();
                        if (dimasz < 0.0)
                        {
                            dimasz = defaultDim.ArrowSize;
                        }
                        this.chunk.Next();
                        break;
                    case 42:
                        dimexo = this.chunk.ReadDouble();
                        if (dimexo < 0.0)
                        {
                            dimexo = defaultDim.ExtLineOffset;
                        }
                        this.chunk.Next();
                        break;
                    case 43:
                        dimdli = this.chunk.ReadDouble();
                        if (dimdli < 0.0)
                        {
                            dimdli = defaultDim.DimBaselineSpacing;
                        }
                        this.chunk.Next();
                        break;
                    case 44:
                        dimexe = this.chunk.ReadDouble();
                        if (dimexe < 0.0)
                        {
                            dimexe = defaultDim.ExtLineExtend;
                        }
                        this.chunk.Next();
                        break;
                    case 45:
                        dimrnd = this.chunk.ReadDouble();
                        if (dimrnd < 0.0)
                        {
                            dimrnd = defaultDim.DimRoundoff;
                        }
                        this.chunk.Next();
                        break;
                    case 46:
                        dimdle = this.chunk.ReadDouble();
                        if (dimdle < 0.0)
                        {
                            dimdle = defaultDim.DimLineExtend;
                        }
                        this.chunk.Next();
                        break;
                    case 47:
                        tolerances.UpperLimit = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 48:
                        tolerances.LowerLimit = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 49:
                        dimfxl = this.chunk.ReadDouble();
                        if (dimfxl < 0.0)
                        {
                            dimfxl = defaultDim.ExtLineFixedLength;
                        }
                        this.chunk.Next();
                        break;
                    case 50:
                        dimjogang = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 69:
                        dimtfill = this.chunk.ReadShort();
                        seenDimtfill = true;
                        this.chunk.Next();
                        break;
                    case 70:
                        short code70 = this.chunk.ReadShort();
                        if (!seenTableFlags && !seenDimtfill)
                        {
                            seenTableFlags = true;
                        }
                        else if (code70 >= 0 && code70 <= 256)
                        {
                            dimtfillclrt = SafeAciColorFromCadIndex(code70, defaultDim.TextFillColor);
                        }
                        this.chunk.Next();
                        break;
                    case 90:
                        dimarcsym = this.chunk.ReadInt();
                        this.chunk.Next();
                        break;
                    case 71:
                        dimtol = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        dimlim = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        dimtih = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 74:
                        dimtoh = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 75:
                        dimse1 = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 76:
                        dimse2 = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 77:
                        dimtad = (DimensionStyleTextVerticalPlacement) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 78:
                        dimzin = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 79:
                        dimazin = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 140:
                        dimtxt = this.chunk.ReadDouble();
                        if (dimtxt <= 0.0)
                        {
                            dimtxt = defaultDim.TextHeight;
                        }
                        this.chunk.Next();
                        break;
                    case 141:
                        dimcen = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 142:
                        dimtsz = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 145:
                        dimtvp = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 288:
                        short userPositioned = this.chunk.ReadShort();
                        if (userPositioned != 0 && userPositioned != 1) throw new FormatException("DIMUPT must be zero or one.");
                        dimupt = userPositioned != 0;
                        this.chunk.Next();
                        break;
                    case 143:
                        double dimaltf = this.chunk.ReadDouble();
                        if (dimaltf <= 0.0)
                        {
                            dimaltf = defaultDim.AlternateUnits.Multiplier;
                        }
                        dimensionStyleAlternateUnits.Multiplier = dimaltf;
                        this.chunk.Next();
                        break;
                    case 144:
                        dimlfac = this.chunk.ReadDouble();
                        if (double.IsNaN(dimlfac) || double.IsInfinity(dimlfac))
                        {
                            throw new FormatException("DIMLFAC must be finite.");
                        }
                        // Scalar admission is exact, not a geometric tolerance test.
                        if (dimlfac == 0.0)
                        {
                            dimlfac = defaultDim.DimScaleLinear;
                        }
                        this.chunk.Next();
                        break;
                    case 146:
                        dimtfac = this.chunk.ReadDouble();
                        if (dimtfac <= 0)
                        {
                            dimtfac = defaultDim.TextFractionHeightScale;
                        }
                        this.chunk.Next();
                        break;
                    case 147:
                        dimgap = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 148:
                        double dimaltrnd = this.chunk.ReadDouble();
                        if (dimaltrnd < 0.0)
                        {
                            dimaltrnd = defaultDim.AlternateUnits.Roundoff;
                        }
                        dimensionStyleAlternateUnits.Roundoff = dimaltrnd;
                        this.chunk.Next();
                        break;
                    case 170:
                        dimensionStyleAlternateUnits.Enabled = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 171:
                        short dimaltd = this.chunk.ReadShort();
                        if (dimaltd < 0)
                        {
                            dimaltd = defaultDim.AlternateUnits.LengthPrecision;
                        }
                        dimensionStyleAlternateUnits.LengthPrecision = dimaltd;
                        this.chunk.Next();
                        break;
                    case 172:
                        dimtofl = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 173:
                        dimsah = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 174:
                        dimtix = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 175:
                        dimsoxd = this.chunk.ReadShort() == 0;
                        this.chunk.Next();
                        break;
                    case 176:
                        dimclrd = SafeAciColorFromCadIndex(this.chunk.ReadShort(), defaultDim.DimLineColor);
                        this.chunk.Next();
                        break;
                    case 177:
                        dimclre = SafeAciColorFromCadIndex(this.chunk.ReadShort(), defaultDim.ExtLineColor);
                        this.chunk.Next();
                        break;
                    case 178:
                        dimclrt = SafeAciColorFromCadIndex(this.chunk.ReadShort(), defaultDim.TextColor);
                        this.chunk.Next();
                        break;
                    case 179:
                        dimadec = this.chunk.ReadShort();
                        if (dimadec < -1)
                        {
                            dimadec = defaultDim.AngularPrecision;
                        }
                        this.chunk.Next();
                        break;
                    case 270:
                        dimunit = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 271:
                        dimdec = this.chunk.ReadShort();
                        if (dimdec < 0)
                        {
                            dimdec = defaultDim.LengthPrecision;
                        }
                        this.chunk.Next();
                        break;
                    case 272:
                        short dimtdec = this.chunk.ReadShort();
                        if (dimtdec < 0)
                        {
                            dimtdec = defaultDim.Tolerances.Precision;
                        }
                        tolerances.Precision = dimtdec;
                        this.chunk.Next();
                        break;
                    case 273:
                        short dimaltu = this.chunk.ReadShort();
                        switch (dimaltu)
                        {
                            case 1:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Scientific;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            case 2:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Decimal;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            case 3:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Engineering;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            case 4:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Architectural;
                                dimensionStyleAlternateUnits.StackUnits = true;
                                break;
                            case 5:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Fractional;
                                dimensionStyleAlternateUnits.StackUnits = true;
                                break;
                            case 6:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Architectural;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            case 7:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Fractional;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            case 8:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.WindowsDesktop;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                            default:
                                dimensionStyleAlternateUnits.LengthUnits = LinearUnitType.Scientific;
                                dimensionStyleAlternateUnits.StackUnits = false;
                                break;
                        }
                        this.chunk.Next();
                        break;
                    case 274:
                        short dimalttd = this.chunk.ReadShort();
                        if (dimalttd < 0)
                        {
                            dimalttd = defaultDim.Tolerances.AlternatePrecision;
                        }
                        tolerances.AlternatePrecision = dimalttd;
                        this.chunk.Next();
                        break;
                    case 275:
                        dimaunit = (AngleUnitType) this.chunk.ReadShort();
                        if (dimaunit == AngleUnitType.SurveyorUnits)
                        {
                            dimaunit = defaultDim.DimAngularUnits;
                        }
                        this.chunk.Next();
                        break;
                    case 276:
                        dimfrac = (FractionFormatType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 277:
                        dimlunit = (LinearUnitType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 278:
                        short dimdsepCode = this.chunk.ReadShort();
                        dimdsep = dimdsepCode == 0 ? '.' : (char) dimdsepCode;
                        this.chunk.Next();
                        break;
                    case 279:
                        dimtmove = (DimensionStyleFitTextMove) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 280:
                        dimjust = (DimensionStyleTextHorizontalPlacement) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 281:
                        dimsd1 = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 282:
                        dimsd2 = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 283:
                        tolerances.VerticalPlacement = (DimensionStyleTolerancesVerticalPlacement) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 284:
                        dimtzin = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 285:
                        dimaltz = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 286:
                        dimalttz = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 287:
                        dimfit = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 289:
                        dimatfit = (DimensionStyleFitOptions) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 290:
                        dimfxlon = this.chunk.ReadBool();
                        this.chunk.Next();
                        break;
                    case 294:
                        dimtxtdirection = this.chunk.ReadBool() ? DimensionStyleTextDirection.RightToLeft : DimensionStyleTextDirection.LeftToRight;
                        this.chunk.Next();
                        break;
                    case 340:
                        dimtxsty = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 341:
                        dimldrblk = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 342:
                        dimblk = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 343:
                        dimblk1 = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 344:
                        dimblk2 = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 345:
                        dimltype = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 346:
                        dimltex1 = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 347:
                        dimltex2 = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 371:
                        dimlwd = (Lineweight) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 372:
                        dimlwe = (Lineweight) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string id = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(id));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            DimensionStyle style = new DimensionStyle(name, false)
            {
                // dimension lines
                DimLineColor = dimclrd,
                DimLineLineweight = dimlwd,
                DimLine1Off = dimsd1,
                DimLine2Off = dimsd2,
                DimBaselineSpacing = dimdli,
                DimLineExtend = dimdle,

                // extension lines
                ExtLineColor = dimclre,
                ExtLineLineweight = dimlwe,
                ExtLine1Off = dimse1,
                ExtLine2Off = dimse2,
                ExtLineOffset = dimexo,
                ExtLineExtend = dimexe,
                ExtLineFixed = dimfxlon,
                ExtLineFixedLength = dimfxl,

                // symbols and arrows
                ArrowSize = dimasz,
                CenterMarkSize = dimcen,
                TickSize = dimtsz,
                TextVerticalPosition = dimtvp,
                UserPositionedText = dimupt,
                JogAngle = dimjogang,
                ArcLengthSymbol = dimarcsym,
                StoredDimUnit = dimunit,
                StoredDimFit = dimfit,

                // text
                TextHeight = dimtxt,
                TextColor = dimclrt,
                TextFillColor = dimtfill == 2 ? dimtfillclrt : null,
                TextVerticalPlacement = dimtad,
                TextHorizontalPlacement = dimjust,
                TextOffset = dimgap,
                TextInsideAlign = dimtih,
                TextOutsideAlign = dimtoh,
                TextDirection = dimtxtdirection,
                TextFractionHeightScale = dimtfac,

                // fit
                FitDimLineForce = dimtofl,
                FitDimLineInside = dimsoxd,
                DimScaleOverall = dimscale,
                FitOptions = dimatfit,
                FitTextInside = dimtix,
                FitTextMove = dimtmove,

                //primary units
                AngularPrecision = dimadec,
                LengthPrecision = dimdec,
                DecimalSeparator = dimdsep,
                DimScaleLinear = dimlfac,
                DimLengthUnits = dimlunit,
                DimAngularUnits = dimaunit,
                FractionType = dimfrac,
                DimRoundoff = dimrnd,

                // alternate units
                AlternateUnits = dimensionStyleAlternateUnits,

                // tolerances
                Tolerances = tolerances
            };

            // suppress angular leading and/or trailing zeros
            if (dimazin == 1)
            {
                style.SuppressAngularLeadingZeros = true;
                style.SuppressAngularTrailingZeros = false;
            }
            else if (dimazin == 2)
            {
                style.SuppressAngularLeadingZeros = false;
                style.SuppressAngularTrailingZeros = true;
            }
            else if (dimazin == 3)
            {
                style.SuppressAngularLeadingZeros = true;
                style.SuppressAngularTrailingZeros = true;
            }
            else
            {
                style.SuppressAngularLeadingZeros = false;
                style.SuppressAngularTrailingZeros = false;
            }

            bool[] suppress = GetLinearZeroesSuppression(dimzin);
            style.SuppressLinearLeadingZeros = suppress[0];
            style.SuppressLinearTrailingZeros = suppress[1];
            style.SuppressZeroFeet = suppress[2];
            style.SuppressZeroInches = suppress[3];

            suppress = GetLinearZeroesSuppression(dimaltz);
            style.AlternateUnits.SuppressLinearLeadingZeros = suppress[0];
            style.AlternateUnits.SuppressLinearTrailingZeros = suppress[1];
            style.AlternateUnits.SuppressZeroFeet = suppress[2];
            style.AlternateUnits.SuppressZeroInches = suppress[3];

            suppress = GetLinearZeroesSuppression(dimtzin);
            style.Tolerances.SuppressLinearLeadingZeros = suppress[0];
            style.Tolerances.SuppressLinearTrailingZeros = suppress[1];
            style.Tolerances.SuppressZeroFeet = suppress[2];
            style.Tolerances.SuppressZeroInches = suppress[3];

            suppress = GetLinearZeroesSuppression(dimalttz);
            style.Tolerances.AlternateSuppressLinearLeadingZeros = suppress[0];
            style.Tolerances.AlternateSuppressLinearTrailingZeros = suppress[1];
            style.Tolerances.AlternateSuppressZeroFeet = suppress[2];
            style.Tolerances.AlternateSuppressZeroInches = suppress[3];

            style.Tolerances.DisplayMethod = DimensionToleranceSettings.Decode(dimtol, dimlim,
                style.Tolerances.UpperLimit, style.Tolerances.LowerLimit);

            string[] textPrefixSuffix = GetDimStylePrefixAndSuffix(dimpost, '<', '>');
            style.DimPrefix = textPrefixSuffix[0];
            style.DimSuffix = textPrefixSuffix[1];

            textPrefixSuffix = GetDimStylePrefixAndSuffix(dimapost, '[', ']');
            style.AlternateUnits.Prefix = textPrefixSuffix[0];
            style.AlternateUnits.Suffix = textPrefixSuffix[1];

            if (xData.Count > 0) this.tableEntryXData.Add(style, xData);

            // store information for post processing. The blocks, text styles, and line types definitions might appear after the dimension style
            if (!dimsah)
            {
                dimblk1 = dimblk;
                dimblk2 = dimblk;
            }
            string[] handles = {dimblk1, dimblk2, dimldrblk, dimtxsty, dimltype, dimltex1, dimltex2};
            this.dimStyleToHandles.Add(style, handles);

            return style;
        }

        private static bool[] GetLinearZeroesSuppression(short token)
        {
            bool[] suppress = new bool[4]; // leading, trailing, feet inches

            // suppress leading and/or trailing zeros 
            if (12 - token <= 0)
            {
                suppress[0] = true;
                suppress[1] = true;
                token -= 12;
            }
            else if (8 - token <= 0)
            {
                suppress[0] = false;
                suppress[1] = true;
                token -= 8;
            }
            else if (4 - token <= 0)
            {
                suppress[0] = true;
                suppress[1] = false;
                token -= 4;
            }
            else
            {
                suppress[0] = false;
                suppress[1] = false;
            }

            // suppress feet and/or inches
            switch (token)
            {
                case 0:
                    suppress[2] = true;
                    suppress[3] = true;
                    break;
                case 1:
                    suppress[2] = false;
                    suppress[3] = false;
                    break;
                case 2:
                    suppress[2] = false;
                    suppress[3] = true;
                    break;
                case 3:
                    suppress[2] = true;
                    suppress[3] = false;
                    break;
                default:
                    suppress[2] = true;
                    suppress[3] = true;
                    break;
            }
            return suppress;
        }

        private static string[] GetDimStylePrefixAndSuffix(string text, char start, char end)
        {
            int index = -1; // first occurrence of '<>' or '[]'
            for (int i = 0; i < text.Length; i++)
            {
                if (text[i] == start)
                {
                    if (i + 1 < text.Length)
                    {
                        if (text[i + 1] == end)
                        {
                            index = i;
                            break;
                        }
                    }
                }
            }

            string prefix;
            string suffix;
            if (index < 0)
            {
                prefix = string.Empty;
                suffix = text;
            }
            else
            {
                prefix = text.Substring(0, index);
                suffix = text.Substring(index + 2, text.Length - (index + 2));
            }

            return new[] {prefix, suffix};
        }

        private Layer ReadLayer()
        {

            string name = string.Empty;
            bool isVisible = true;
            bool plot = true;
            AciColor color = AciColor.Default;
            Linetype linetype = Linetype.Continuous;
            Lineweight lineweight = Lineweight.Default;
            LayerFlags flags = LayerFlags.None;
            string colorName = null;
            string materialHandle = null;
            string plotStyleNameHandle = null;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.TableRecord || marker == SubclassMarker.Layer;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (LayerFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 62:
                        short index = this.chunk.ReadShort();
                        if (index < 0)
                        {
                            isVisible = false;
                            index = index == short.MinValue ? (short) 7 : Math.Abs(index);
                        }
                        if (!color.UseTrueColor)
                        {
                            color = index >= 0 && index <= 256 ? AciColor.FromCadIndex(index) : AciColor.Default;
                        }
                        // layer color cannot be ByLayer or ByBlock
                        if (color.IsByLayer || color.IsByBlock)
                        {
                            color = AciColor.Default;
                        }
                        this.chunk.Next();
                        break;
                    case 420: // the layer uses true color
                        color = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 430:
                        colorName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 347:
                        materialHandle = this.chunk.ReadHex();
                        if (materialHandle == "0") materialHandle = null;
                        this.chunk.Next();
                        break;
                    case 390:
                        plotStyleNameHandle = this.chunk.ReadHex();
                        if (plotStyleNameHandle == "0") plotStyleNameHandle = null;
                        this.chunk.Next();
                        break;
                    case 6:
                        string linetypeName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        linetype = this.GetLinetype(linetypeName);
                        // layer linetype cannot be ByLayer or ByBlock
                        if (linetype.IsByLayer || linetype.IsByBlock)
                        {
                            linetype = Linetype.Continuous;
                        }
                        this.chunk.Next();
                        break;
                    case 290:
                        plot = this.chunk.ReadBool();
                        this.chunk.Next();
                        break;
                    case 370:
                        lineweight = (Lineweight) this.chunk.ReadShort();
                        // layer lineweight cannot be ByLayer or ByBlock
                        if (lineweight == Lineweight.ByLayer || lineweight == Lineweight.ByBlock)
                        {
                            lineweight = Lineweight.Default;
                        }
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            Layer layer = new Layer(name, false)
            {
                Color = color,
                Linetype = linetype,
                IsVisible = isVisible,
                IsFrozen = flags.HasFlag(LayerFlags.Frozen),
                IsFrozenInNewViewports = flags.HasFlag(LayerFlags.FrozenNewViewports),
                IsLocked = flags.HasFlag(LayerFlags.Locked),
                Plot = plot,
                Lineweight = lineweight,
                ColorName = colorName,
                MaterialHandle = materialHandle,
                PlotStyleNameHandle = plotStyleNameHandle
            };

            if (xData.Count > 0)
            {
                this.tableEntryXData.Add(layer, xData);
            }

            return layer;
        }

        private Linetype ReadLinetype(out bool isComplex)
        {

            isComplex = false;
            string name = null;
            string description = null;
            List<LinetypeSegment> segments = new List<LinetypeSegment>();
            List<XData> xData = new List<XData>();

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 2: // line type name is case insensitive
                        name = this.chunk.ReadString();
                        if (string.Equals(name, Linetype.ByLayerName, StringComparison.OrdinalIgnoreCase))
                        {
                            name = Linetype.ByLayerName;
                        }
                        else if (string.Equals(name, Linetype.ByBlockName, StringComparison.OrdinalIgnoreCase))
                        {
                            name = Linetype.ByBlockName;
                        }
                        name = this.DecodeEncodedNonAsciiCharacters(name);
                        this.chunk.Next();
                        break;
                    case 3: // line type description
                        description = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 73:
                        //number of segments (not needed)
                        this.chunk.Next();
                        break;
                    case 40:
                        //length of the line type segments (not needed)
                        this.chunk.Next();
                        break;
                    case 49:
                        // read linetype segments multiple entries
                        double length = this.chunk.ReadDouble();
                        // code 49 may be followed by optional code 74 that defines if the linetype segment is simple, text or shape
                        this.chunk.Next();
                        short type = 0;
                        if (this.chunk.Code == 74)
                        {
                            type = this.chunk.ReadShort();
                            this.chunk.Next();
                        }

                        LinetypeSegment segment;
                        if (type == 0)
                        {
                            segment = new LinetypeSimpleSegment(length);
                        }
                        else
                        {
                            isComplex = true;
                            segment = this.ReadLinetypeComplexSegment(type, length);
                        }
                        if(segment != null) segments.Add(segment);

                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            Linetype linetype = new Linetype(name, segments, description, false);
            if (xData.Count > 0)
            {
                this.tableEntryXData.Add(linetype, xData);
            }
            return linetype;
        }

        private LinetypeSegment ReadLinetypeComplexSegment(int type, double length)
        {
            string text = string.Empty;
            short shapeNumber = 0;
            string handleToStyle = string.Empty;
            Vector2 offset = Vector2.Zero;
            double rotation = 0.0;
            double scale = 1.0;

            // read until a new linetype segment is found, XData starts, or the end of the linetype definition
            while (this.chunk.Code != 49 && this.chunk.Code != 0 && this.chunk.Code != 1001)
            {
                switch (this.chunk.Code)
                {
                    case 75:
                        shapeNumber = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 340:
                        handleToStyle = this.chunk.ReadString();
                        this.chunk.Next();
                        break;
                    case 46:
                        scale = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 44:
                        offset.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 45:
                        offset.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 9:
                        text = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (string.IsNullOrEmpty(handleToStyle))
            {
                return null;
            }

            LinetypeSegment segment;
            LinetypeSegmentRotationType rt = (type & 8) != 0
                ? LinetypeSegmentRotationType.Upright
                : (type & 1) == 1
                    ? LinetypeSegmentRotationType.Absolute
                    : LinetypeSegmentRotationType.Relative;
            if ((type & 2) == 2)
            {
                segment = new LinetypeTextSegment(text, TextStyle.Default, length, offset, rt, rotation, scale);
            }
            else if ((type & 4) == 4)
            {
                segment = new LinetypeShapeSegment("NOSHAPE", ShapeStyle.Default, length, offset, rt, rotation, scale);
                this.linetypeShapeSegmentToNumber.Add((LinetypeShapeSegment) segment, shapeNumber);
            }
            else
            {
                return null;
            }

            this.linetypeSegmentStyleHandles.Add(segment, handleToStyle);
            
            return segment;
        }

        private DxfObject ReadTextStyle()
        {
            if (this.chunk.Code != 100 || this.chunk.ReadString() != SubclassMarker.TextStyle)
                throw new InvalidDataException("STYLE requires AcDbTextStyleTableRecord.");

            string name = string.Empty, file = string.Empty, bigFont = string.Empty;
            TextStyleFlags flags = TextStyleFlags.None;
            short generationFlags = 0;
            double height = 0.0, widthFactor = 1.0, obliqueAngle = 0.0;
            double? lastHeight = null;
            var seen = new HashSet<short>();
            var xData = new List<XData>();
            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                short code = this.chunk.Code;
                if ((code == 2 || code == 3 || code == 4 || code == 70 || code == 71 ||
                     code == 40 || code == 41 || code == 42 || code == 50) && !seen.Add(code))
                    throw new InvalidDataException("Duplicate STYLE group " + code + ".");
                switch (code)
                {
                    case 2: name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString()); break;
                    case 3: file = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString()); break;
                    case 4: bigFont = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString()); break;
                    case 70: flags = (TextStyleFlags)this.chunk.ReadShort(); break;
                    case 71: generationFlags = this.chunk.ReadShort(); break;
                    case 40:
                        height = this.chunk.ReadDouble();
                        if (height < 0.0) height = 0.0;
                        break;
                    case 41:
                        widthFactor = this.chunk.ReadDouble();
                        if (widthFactor < 0.01 || widthFactor > 100.0) widthFactor = 1.0;
                        break;
                    case 42: lastHeight = this.chunk.ReadDouble(); break;
                    case 50:
                        obliqueAngle = this.chunk.ReadDouble();
                        if (obliqueAngle < -85.0 || obliqueAngle > 85.0) obliqueAngle = 0.0;
                        break;
                    case 100: throw new InvalidDataException("Unexpected subclass inside STYLE.");
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        xData.Add(this.ReadXDataRecord(CreateApplicationRegistry(appId)));
                        continue;
                    default:
                        if (code >= 1000 && code <= 1071)
                            throw new InvalidDataException("STYLE XData requires an application registry.");
                        break;
                }
                this.chunk.Next();
            }

            DxfObject result;
            if ((flags & TextStyleFlags.Shape) != 0)
            {
                if (string.IsNullOrEmpty(file)) file = FileNotValid + ".SHX";
                result = new ShapeStyle("ShapeStyle - " + ++this.shapeStyleCounter, file, height, widthFactor, obliqueAngle)
                {
                    Flags = flags, TextGenerationFlags = generationFlags, LastHeight = lastHeight
                };
            }
            else
            {
                if (!TableObject.IsValidName(name)) return null;
                var style = new TextStyle(name, TextStyle.DefaultFont, false)
                {
                    Flags = flags, TextGenerationFlags = generationFlags, LastHeight = lastHeight,
                    Height = height, WidthFactor = widthFactor, ObliqueAngle = obliqueAngle
                };
                // Group 3/4 and the ACAD font prefix are independent stored data.
                // Preserve empty and extensionless file names as well as valid paths.
                style.SetStoredFontFiles(file, bigFont);
                result = style;
            }
            if (xData.Count > 0) this.tableEntryXData.Add(result, xData);
            return result;
        }

        private UCS ReadUCS()
        {

            string name = string.Empty;
            short orthographicViewType = 0; string baseUcsHandle = null;
            var baseContext = new UcsBaseContext();
            Vector3 origin = Vector3.Zero;
            Vector3 xDir = Vector3.UnitX;
            Vector3 yDir = Vector3.UnitY;
            double elevation = 0.0;
            UcsFlags flags = UcsFlags.None;
            var relationshipCodes = new HashSet<short>();
            Dictionary<UcsOrthographicType, Vector3> orthographicOrigins = new Dictionary<UcsOrthographicType, Vector3>();
            UcsOrthographicType orthographicType = 0;
            Vector3 orthographicOrigin = Vector3.Zero;
            int orthographicComponents = 0;
            List<XData> xData = new List<XData>();

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                baseContext.Observe(this.chunk.Code, this.chunk.Value);
                switch (this.chunk.Code)
                {
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 10:
                        origin.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        origin.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        origin.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        xDir.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        xDir.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        xDir.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        yDir.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        yDir.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        yDir.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 70:
                        if (!relationshipCodes.Add(70)) throw new InvalidDataException("Duplicate UCS flags.");
                        flags = (UcsFlags)this.chunk.ReadShort(); this.chunk.Next(); break;
                    case 79:
                        if (baseContext.IsPublic)
                        {
                            if (!relationshipCodes.Add(79)) throw new InvalidDataException("Duplicate UCS orthographic view type.");
                            orthographicViewType = this.chunk.ReadShort();
                            if (orthographicViewType < 0 || orthographicViewType > 6) throw new InvalidDataException("Unsupported UCS orthographic view type outside 0 through 6.");
                        }
                        this.chunk.Next(); break;
                    case 346:
                        if (baseContext.IsPublic)
                        {
                            if (baseUcsHandle != null) throw new InvalidDataException("Duplicate UCS base-reference group 346.");
                            baseUcsHandle = this.chunk.ReadHex();
                        }
                        this.chunk.Next(); break;
                    case 71:
                        CompleteUcsOrthographicOrigin(orthographicOrigins, orthographicType, orthographicOrigin, orthographicComponents);
                        orthographicType = (UcsOrthographicType) this.chunk.ReadShort();
                        if (orthographicType < UcsOrthographicType.Top || orthographicType > UcsOrthographicType.Right)
                        {
                            throw new InvalidDataException("UCS group 71 must identify an orthographic type in the range 1 through 6.");
                        }
                        orthographicOrigin = Vector3.Zero;
                        orthographicComponents = 0;
                        this.chunk.Next();
                        break;
                    case 13:
                    case 23:
                    case 33:
                        int component = this.chunk.Code == 13 ? 1 : this.chunk.Code == 23 ? 2 : 4;
                        if (orthographicType == 0 || (orthographicComponents & component) != 0)
                        {
                            throw new InvalidDataException("UCS orthographic origin coordinates must follow group 71 and occur only once per pair.");
                        }
                        double coordinate = this.chunk.ReadDouble();
                        if (component == 1) orthographicOrigin.X = coordinate;
                        else if (component == 2) orthographicOrigin.Y = coordinate;
                        else orthographicOrigin.Z = coordinate;
                        orthographicComponents |= component;
                        this.chunk.Next();
                        break;
                    case 146:
                        elevation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            CompleteUcsOrthographicOrigin(orthographicOrigins, orthographicType, orthographicOrigin, orthographicComponents);


            if (!TableObject.IsValidName(name))
            {
                if (orthographicViewType != 0 || baseUcsHandle != null) throw new InvalidDataException("A UCS base relationship requires a retained, valid UCS name.");
                return null;
            }

            if (Vector3.Equals(Vector3.Zero, xDir, 0.0) ||
                Vector3.Equals(Vector3.Zero, yDir, 0.0) ||
                !Vector3.ArePerpendicular(xDir, yDir))
            {
                xDir = Vector3.UnitX;
                yDir = Vector3.UnitY;
            }

            UCS ucs = new UCS(name, origin, xDir, yDir, false) { Elevation = elevation, Flags = flags };
            this.CompleteUcsBase(ucs, orthographicViewType, baseUcsHandle);
            foreach (KeyValuePair<UcsOrthographicType, Vector3> pair in orthographicOrigins)
            {
                ucs.SetOrthographicOrigin(pair.Key, pair.Value);
            }
            if (xData.Count > 0)
            {
                this.tableEntryXData.Add(ucs, xData);
            }
            return ucs;
        }

        private static void CompleteUcsOrthographicOrigin(Dictionary<UcsOrthographicType, Vector3> origins,
            UcsOrthographicType type, Vector3 origin, int components)
        {
            if (type == 0) return;
            if (components != 7)
            {
                throw new InvalidDataException("A UCS orthographic origin pair requires all three coordinate groups 13, 23 and 33.");
            }
            if (origins.ContainsKey(type))
            {
                throw new InvalidDataException("A UCS record cannot contain duplicate orthographic origin types.");
            }
            origins.Add(type, origin);
        }


        private Block ReadBlock()
        {
            SourceRecordIdentity source = this.CurrentSourceRecord;
            Debug.Assert(this.chunk.ReadString() == DxfObjectCode.BeginBlock);

            Layer layer = Layer.Default;
            string name = string.Empty;
            string description = String.Empty;
            string handle = string.Empty;
            string xrefFile = string.Empty;
            BlockTypeFlags type = BlockTypeFlags.None;
            Vector3 basePoint = Vector3.Zero;
            List<EntityObject> entities = new List<EntityObject>();
            List<AttributeDefinition> attDefs = new List<AttributeDefinition>();
            List<XData> xData = new List<XData>();

            bool publicSubclass = true;
            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 102)
                {
                    if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                    {
                        this.SkipControlGroup();
                    }
                    else
                    {
                        this.chunk.Next();
                    }
                    continue;
                }
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.Entity || marker == SubclassMarker.BlockBegin;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 1:
                        xrefFile = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 4:
                        description = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 8:
                        string layerName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        layer = this.GetLayer(layerName);
                        this.chunk.Next();
                        break;
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        type = (BlockTypeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 10:
                        basePoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        basePoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        basePoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 3:
                        //I don't know the reason of these duplicity since code 2 also contains the block name
                        //The program EASE exports code 3 with an empty string (use it or don't use it but do NOT mix information)
                        //name = dxfPairInfo.Value;
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        if (this.chunk.Code >= 1000 && this.chunk.Code <= 1071)
                        {
                            throw new Exception("The extended data of an entity must start with the application registry code.");
                        }
                        this.chunk.Next();
                        break;
                }
            }

            // read block entities
            while (this.chunk.ReadString() != DxfObjectCode.EndBlock &&
                   this.chunk.ReadString() != DxfObjectCode.EndSection &&
                   this.chunk.ReadString() != DxfObjectCode.EndOfFile)
            {
                DxfObject dxfObject = this.ReadEntity(true);
                if (dxfObject != null)
                {
                    if (dxfObject is AttributeDefinition attDef)
                    {
                        attDefs.Add(attDef);
                    }

                    if (dxfObject is EntityObject entity)
                    {
                        entities.Add(entity);
                    }
                }
            }

            // read the end block object until a new element is found
            SourceRecordIdentity endSource = this.CurrentSourceRecord;
            string endBlockHandle = string.Empty;
            var endBlockXData = new List<XData>();
            if (this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndBlock)
            {
                this.chunk.Next();
                bool endPublicSubclass = true;
                while (this.chunk.Code != 0)
                {
                    if (this.chunk.Code == 102)
                    {
                        if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        continue;
                    }
                    if (this.chunk.Code == 100)
                    {
                        string marker = this.chunk.ReadString();
                        endPublicSubclass = marker == SubclassMarker.Entity || marker == SubclassMarker.BlockEnd;
                        this.chunk.Next();
                        continue;
                    }
                    if (!endPublicSubclass && this.chunk.Code != 1001)
                    {
                        this.chunk.Next();
                        continue;
                    }
                    switch (this.chunk.Code)
                    {
                        case 5:
                            endBlockHandle = this.chunk.ReadHex();
                            this.chunk.Next();
                            break;
                        case 8:
                            // the EndBlock layer and the Block layer are the same
                            this.chunk.Next();
                            break;
                        case 1001:
                            string endAppId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                            endBlockXData.Add(this.ReadXDataRecord(CreateApplicationRegistry(endAppId)));
                            break;
                        default:
                            if (this.chunk.Code >= 1000 && this.chunk.Code <= 1071)
                                throw new InvalidDataException("The extended data of ENDBLK must start with the application registry code.");
                            this.chunk.Next();
                            break;
                    }
                }
            }

            if (string.IsNullOrEmpty(name))
            {
                return null;
            }

            // Workaround for Blocks without its associated BLOCK_RECORD, this may end up in a loose of information
            this.blockRecords.TryGetValue(name, out BlockRecord blockRecord);
            if (blockRecord == null)
            {
                // BLOCK_RECORD can be absent with an omitted TABLES section.
                blockRecord = new BlockRecord(name);
                this.AdvanceSyntheticHandleSeed();
                this.doc.NumHandles = blockRecord.AssignHandle(this.doc.NumHandles);
            }

            //if (!this.blockRecords.TryGetValue(name, out BlockRecord blockRecord))
            //{
            //    throw new Exception(string.Format("The block record {0} is not defined.", name));
            //}

            Block block;

            if (type.HasFlag(BlockTypeFlags.XRef))
            {
                if (string.IsNullOrEmpty(xrefFile))
                {
                    xrefFile = FileNotValid;
                }

                if (xrefFile.IndexOfAny(Path.GetInvalidPathChars()) != -1)
                {
                    xrefFile = FileNotValid;
                }

                block = new Block(name, xrefFile)
                {
                    Handle = handle,
                    Description = description,
                    Owner = blockRecord,
                    Origin = basePoint,
                    Layer = layer,
                    Flags = type,
                };
            }
            else
            {
                block = new Block(name, null, null, false)
                {
                    Handle = handle,
                    Description = description,
                    Owner = blockRecord,
                    Origin = basePoint,
                    Layer = layer,
                    Flags = type,
                };
            }

            block.End.Handle = endBlockHandle;
            this.RecordSourceObject(block, source);
            this.RecordSourceObject(block.End, endSource);
            block.XData.AddRange(xData);
            block.End.XData.AddRange(endBlockXData);

            if (name.StartsWith(Block.DefaultPaperSpaceName, StringComparison.OrdinalIgnoreCase))
            {
                // the DXF is not consistent with the way they handle entities that belong to different paper spaces.
                // While the entities of *Paper_Space block are stored in the ENTITIES section as the *Model_Space,
                // the list of entities in *Paper_Space# are stored in the block definition itself.
                // As all this entities do not need an insert entity to have a visual representation,
                // they will be stored in the global entities lists together with the rest of the entities of *Model_Space and *Paper_Space
                foreach (EntityObject entity in entities)
                {
                    this.entityList.Add(entity, blockRecord.Handle);
                }

                // this kind of blocks do not store attribute definitions
            }
            else
            {
                // add attribute definitions
                foreach (AttributeDefinition attDef in attDefs)
                {
                    // AutoCAD allows duplicate tags in attribute definitions, but this library does not having duplicate tags is not recommended in any way,
                    // since there will be no way to know which is the definition associated to the insert attribute
                    if (!block.AttributeDefinitions.ContainsTag(attDef.Tag))
                    {
                        block.AttributeDefinitions.Add(attDef);
                    }
                }
                // block entities for post processing (MLines and Images references other objects (MLineStyle and ImageDefinition) that will be defined later
                if (!this.blockEntities.ContainsKey(block))
                {
                    this.blockEntities.Add(block, entities);
                }
            }

            return block;
        }

        private AttributeDefinition ReadAttributeDefinition()
        {
            string tag = string.Empty;
            string text = string.Empty;
            string value = string.Empty;
            AttributeFlags flags = AttributeFlags.None;
            Vector3 firstAlignmentPoint = Vector3.Zero;
            Vector3 secondAlignmentPoint = Vector3.Zero;
            bool hasSecondAlignmentPoint = false;
            TextStyle style = TextStyle.Default;
            double height = 0.0;
            double width = 1.0;
            double widthFactor = 0.0;
            double thickness = 0.0;
            short horizontalAlignment = 0;
            short verticalAlignment = 0;
            double rotation = 0.0;
            bool hasRotation = false;
            double obliqueAngle = 0.0;
            bool isBackward = false;
            bool isUpsideDown = false;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            var attributeText = new AttributeTextReadState(true);
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    if (marker == SubclassMarker.Text)
                    {
                        publicSubclass = true;
                        this.chunk.Next();
                        continue;
                    }
                    if (marker == SubclassMarker.AttributeDefinition || marker == "AcDbXrecord")
                    {
                        publicSubclass = true;
                        if (this.TryReadAttributeText(attributeText)) continue;
                    }
                    publicSubclass = false;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                if (this.TryReadAttributeText(attributeText)) continue;
                switch (this.chunk.Code)
                {
                    case 1:
                        value = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 2:
                        tag = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 3:
                        text = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (AttributeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 10:
                        firstAlignmentPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        firstAlignmentPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        firstAlignmentPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        secondAlignmentPoint.X = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 21:
                        secondAlignmentPoint.Y = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 31:
                        secondAlignmentPoint.Z = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 7:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.TextStyle;
                        }
                        style = this.GetTextStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 40:
                        height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        widthFactor = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        hasRotation = true;
                        this.chunk.Next();
                        break;
                    case 51:
                        obliqueAngle = MathHelper.NormalizeAngle(this.chunk.ReadDouble());
                        if (obliqueAngle > 180)
                        {
                            obliqueAngle -= 360;
                        }
                        if (obliqueAngle < -85.0 || obliqueAngle > 85.0)
                        {
                            obliqueAngle = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 71:
                        short textGeneration = this.chunk.ReadShort();
                        isBackward = (textGeneration & 2) != 0;
                        isUpsideDown = (textGeneration & 4) != 0;
                        this.chunk.Next();
                        break;
                    case 72:
                        horizontalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 74:
                        verticalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            TextAlignment alignment = ObtainAlignment(horizontalAlignment, verticalAlignment);

            Vector3 ocsBasePoint;

            switch (alignment)
            {
                case TextAlignment.BaselineLeft:
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                case TextAlignment.Fit:
                case TextAlignment.Aligned:
                    width = hasSecondAlignmentPoint ? (secondAlignmentPoint - firstAlignmentPoint).Modulus() : 1.0;
                    if (width <= 0.0)
                    {
                        width = 1.0;
                    }
                    if (!hasRotation && hasSecondAlignmentPoint)
                    {
                        Vector2 alignDelta = new Vector2(secondAlignmentPoint.X - firstAlignmentPoint.X, secondAlignmentPoint.Y - firstAlignmentPoint.Y);
                        if (!Vector2.Equals(Vector2.Zero, alignDelta, 0.0))
                        {
                            rotation = Vector2.Angle(alignDelta) * MathHelper.RadToDeg;
                        }
                    }
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                default:
                    ocsBasePoint = hasSecondAlignmentPoint ? secondAlignmentPoint : firstAlignmentPoint;
                    break;
            }

            height = this.ResolveTextHeight(height, style);
            double resolvedWidthFactor = widthFactor <= 0.0 ? style.WidthFactor : widthFactor;
            if (resolvedWidthFactor < 0.01) resolvedWidthFactor = 0.01;
            else if (resolvedWidthFactor > 100.0) resolvedWidthFactor = 100.0;

            if (string.IsNullOrEmpty(tag))
                throw new FormatException("The attribute definition tag cannot be null or empty.");

            AttributeDefinition attDef = new AttributeDefinition(tag)
            {
                Position = MathHelper.Transform(ocsBasePoint, normal, CoordinateSystem.Object, CoordinateSystem.World),
                Normal = normal,
                Alignment = alignment,
                Prompt = text,
                Value = value,
                Flags = flags,
                Style = style,
                Height = height,
                Width = width,
                WidthFactor = resolvedWidthFactor,
                ObliqueAngle = obliqueAngle,
                Rotation = rotation,
                Thickness = thickness,
                IsBackward = isBackward,
                IsUpsideDown = isUpsideDown
            };

            attDef.TextState = attributeText.Finish();
            attDef.XData.AddRange(xData);
            return attDef;
        }

        private Attribute ReadAttribute(Block block, bool isBlockEntity = false)
        {
            SourceRecordIdentity source = this.CurrentSourceRecord;
            string handle = null;
            Layer layer = Layer.Default;
            AciColor color = AciColor.ByLayer;
            Linetype linetype = Linetype.ByLayer;
            Lineweight lineweight = Lineweight.ByLayer;
            double linetypeScale = 1.0;
            bool isVisible = true;
            Transparency transparency = Transparency.ByLayer;
            var commonData = new EntityCommonDataReader();

            AttributeFlags flags = AttributeFlags.None;
            Vector3 firstAlignmentPoint = Vector3.Zero;
            Vector3 secondAlignmentPoint = Vector3.Zero;
            bool hasSecondAlignmentPoint = false;
            TextStyle style = TextStyle.Default;
            double height = 0.0;
            double width = 1.0;
            double widthFactor = 0.0;
            double obliqueAngle = 0.0;
            double thickness = 0.0;
            short horizontalAlignment = 0;
            short verticalAlignment = 0;
            double rotation = 0.0;
            bool hasRotation = false;
            bool isBackward = false;
            bool isUpsideDown = false;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            var attributeText = new AttributeTextReadState(false);

            // DxfObject codes
            this.chunk.Next();
            while (this.chunk.Code != 100)
            {
                switch (this.chunk.Code)
                {
                    case 0:
                        throw new Exception(string.Format("Premature end of entity {0} definition.", DxfObjectCode.Attribute));
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 102:
                        if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // AcDbEntity common codes
            if (this.chunk.ReadString() != SubclassMarker.Entity)
                throw new InvalidDataException("Expected AcDbEntity common subclass for ATTRIB.");
            this.chunk.Next();
            while (this.chunk.Code != 100)
            {
                switch (this.chunk.Code)
                {
                    case 0:
                        throw new Exception(string.Format("Premature end of entity {0} definition.", DxfObjectCode.Attribute));
                    case 8: // layer code
                        string layerName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        layer = this.GetLayer(layerName);
                        this.chunk.Next();
                        break;
                    case 62: // ACI color code
                        if (!color.UseTrueColor)
                        {
                            color = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        }
                        this.chunk.Next();
                        break;
                    case 440: //transparency
                        transparency = Transparency.FromAlphaValue(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 430:
                    case 284:
                    case 92:
                    case 160:
                    case 310:
                    case 347:
                    case 380:
                    case 390:
                        this.ReadEntityCommonData(commonData);
                        this.chunk.Next();
                        break;
                    case 420: // the entity uses true color
                        color = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 6: // type line code
                        string linetypeName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        linetype = this.GetLinetype(linetypeName);
                        this.chunk.Next();
                        break;
                    case 370: // line weight code
                        lineweight = (Lineweight) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 48: // line type scale
                        linetypeScale = this.chunk.ReadDouble();
                        if (linetypeScale <= 0.0)
                        {
                            linetypeScale = 1.0;
                        }
                        this.chunk.Next();
                        break;
                    case 60: //object visibility
                        isVisible = this.chunk.ReadShort() == 0;
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            commonData.Complete();
            if (this.chunk.ReadString() == SubclassMarker.Entity)
                throw new InvalidDataException("Duplicate AcDbEntity common subclass.");

            AttributeDefinition attDef = null;
            string attTag = string.Empty;
            string value = string.Empty;
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    if (marker == SubclassMarker.Text)
                    {
                        publicSubclass = true;
                        this.chunk.Next();
                        continue;
                    }
                    if (marker == SubclassMarker.Attribute || marker == "AcDbXrecord")
                    {
                        publicSubclass = true;
                        if (this.TryReadAttributeText(attributeText)) continue;
                    }
                    publicSubclass = false;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                if (this.TryReadAttributeText(attributeText)) continue;
                switch (this.chunk.Code)
                {
                    case 2:
                        attTag = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        // seems that some programs may export insert entities with attributes which definitions are not defined in the block
                        // if it is not present the insert attribute will have a null definition
                        if (!isBlockEntity && block != null)
                        {
                            block.AttributeDefinitions.TryGetValue(attTag, out attDef);
                        }
                        this.chunk.Next();
                        break;
                    case 1:
                        value = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (AttributeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 10:
                        firstAlignmentPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        firstAlignmentPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        firstAlignmentPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        secondAlignmentPoint.X = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 21:
                        secondAlignmentPoint.Y = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 31:
                        secondAlignmentPoint.Z = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 7:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.TextStyle;
                        }
                        style = this.GetTextStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 40:
                        height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        widthFactor = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        hasRotation = true;
                        this.chunk.Next();
                        break;
                    case 51:
                        obliqueAngle = MathHelper.NormalizeAngle(this.chunk.ReadDouble());
                        if (obliqueAngle > 180)
                        {
                            obliqueAngle -= 360;
                        }
                        if (obliqueAngle < -85.0 || obliqueAngle > 85.0)
                        {
                            obliqueAngle = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 71:
                        short textGeneration = this.chunk.ReadShort();
                        isBackward = (textGeneration & 2) != 0;
                        isUpsideDown = (textGeneration & 4) != 0;
                        this.chunk.Next();
                        break;
                    case 72:
                        horizontalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 74:
                        verticalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            TextAlignment alignment = ObtainAlignment(horizontalAlignment, verticalAlignment);

            Vector3 ocsBasePoint;

            switch (alignment)
            {
                case TextAlignment.BaselineLeft:
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                case TextAlignment.Fit:
                case TextAlignment.Aligned:
                    width = hasSecondAlignmentPoint ? (secondAlignmentPoint - firstAlignmentPoint).Modulus() : 1.0;
                    if (width <= 0.0)
                    {
                        width = 1.0;
                    }
                    if (!hasRotation && hasSecondAlignmentPoint)
                    {
                        Vector2 alignDelta = new Vector2(secondAlignmentPoint.X - firstAlignmentPoint.X, secondAlignmentPoint.Y - firstAlignmentPoint.Y);
                        if (!Vector2.Equals(Vector2.Zero, alignDelta, 0.0))
                        {
                            rotation = Vector2.Angle(alignDelta) * MathHelper.RadToDeg;
                        }
                    }
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                default:
                    ocsBasePoint = hasSecondAlignmentPoint ? secondAlignmentPoint : firstAlignmentPoint;
                    break;
            }

            if (string.IsNullOrEmpty(attTag))
                throw new FormatException("The attribute tag cannot be null or empty.");

            height = this.ResolveTextHeight(height, style);
            double resolvedWidthFactor = widthFactor <= 0.0 ? style.WidthFactor : widthFactor;
            if (resolvedWidthFactor < 0.01) resolvedWidthFactor = 0.01;
            else if (resolvedWidthFactor > 100.0) resolvedWidthFactor = 100.0;

            Attribute attribute = new Attribute(attTag)
            {
                Handle = handle,
                Color = color,
                Layer = layer,
                Linetype = linetype,
                Lineweight = lineweight,
                LinetypeScale = linetypeScale,
                Transparency = transparency,
                IsVisible = isVisible,
                Definition = attDef,
                Thickness = thickness,
                Position = MathHelper.Transform(ocsBasePoint, normal, CoordinateSystem.Object, CoordinateSystem.World),
                Normal = normal,
                Alignment = alignment,
                Value = value,
                Flags = flags,
                Style = style,
                Height = height,
                Width = width,
                WidthFactor = resolvedWidthFactor,
                ObliqueAngle = obliqueAngle,
                Rotation = rotation,
                IsBackward = isBackward,
                IsUpsideDown = isUpsideDown
            };

            attribute.ColorName = commonData.ColorName;
            attribute.ShadowMode = commonData.ShadowMode;
            attribute.ProxyGraphics = commonData.ProxyGraphics;
            attribute.MaterialHandle = commonData.MaterialHandle;
            attribute.PlotStyleNameType = commonData.PlotStyleNameType;
            attribute.PlotStyleNameHandle = commonData.PlotStyleNameHandle;
            attribute.TextState = attributeText.Finish();
            attribute.XData.AddRange(xData);

            this.RecordSourceObject(attribute, source);
            return attribute;
        }

        #endregion

        #region entity methods

        private DxfObject ReadEntity(bool isBlockEntity)
        {
            if (IsOpaqueEntityCandidate(this.chunk.ReadString())) return this.ReadOpaqueEntity(isBlockEntity);
            SourceRecordIdentity source = this.CurrentSourceRecord;
            string handle = null;
            bool duplicateHandle = false;
            string owner = null;
            Layer layer = Layer.Default;
            AciColor color = AciColor.ByLayer;
            Linetype linetype = Linetype.ByLayer;
            Lineweight lineweight = Lineweight.ByLayer;
            double linetypeScale = 1.0;
            bool isVisible = true;
            bool isPaperSpace = false;
            Transparency transparency = Transparency.ByLayer;
            var commonData = new EntityCommonDataReader();

            DxfObject dxfObject;

            string dxfCode = this.chunk.ReadString();
            this.chunk.Next();

            // DxfObject common codes
            while (this.chunk.Code != 100)
            {
                switch (this.chunk.Code)
                {
                    case 0:
                        throw new Exception(string.Format("Premature end of entity {0} definition.", dxfCode));
                    case 5:
                        if (handle != null) duplicateHandle = true;
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 102:
                        this.ReadExtensionDictionaryGroup();
                        if (this.chunk.Code != 0) this.chunk.Next();
                        break;
                    case 330:
                        owner = this.chunk.ReadHex();
                        if (owner == "0")
                        {
                            owner = null;
                        }
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // AcDbEntity common codes
            if (this.chunk.ReadString() != SubclassMarker.Entity)
                throw new InvalidDataException("Expected AcDbEntity common subclass.");
            this.chunk.Next();
            while (this.chunk.Code != 100)
            {
                switch (this.chunk.Code)
                {
                    case 0:
                        throw new Exception(string.Format("Premature end of entity {0} definition.", dxfCode));
                    case 8: //layer code
                        string layerName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        layer = this.GetLayer(layerName);
                        this.chunk.Next();
                        break;
                    case 62: //ACI color code
                        if (!color.UseTrueColor)
                        {
                            color = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        }
                        this.chunk.Next();
                        break;
                    case 430:
                    case 284:
                    case 92:
                    case 160:
                    case 310:
                    case 347:
                    case 380:
                    case 390:
                        this.ReadEntityCommonData(commonData);
                        this.chunk.Next();
                        break;
                    case 420: //the entity uses true color
                        color = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 440: //transparency
                        transparency = Transparency.FromAlphaValue(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 6: //type line code
                        string linetypeName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        linetype = this.GetLinetype(linetypeName);
                        this.chunk.Next();
                        break;
                    case 370: //line weight code
                        lineweight = (Lineweight) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 48: //line type scale
                        linetypeScale = this.chunk.ReadDouble();
                        if (linetypeScale <= 0.0)
                        {
                            linetypeScale = 1.0;
                        }
                        this.chunk.Next();
                        break;
                    case 60: //object visibility
                        isVisible = this.chunk.ReadShort() == 0;
                        this.chunk.Next();
                        break;
                    case 67: //model or paper space
                        isPaperSpace = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            commonData.Complete();
            if (this.chunk.ReadString() == SubclassMarker.Entity)
                throw new InvalidDataException("Duplicate AcDbEntity common subclass.");

            switch (dxfCode)
            {
                case DxfObjectCode.Arc:
                    dxfObject = this.ReadArc();
                    break;
                case DxfObjectCode.AttributeDefinition:
                    dxfObject = this.ReadAttributeDefinition();
                    break;
                case DxfObjectCode.Circle:
                    dxfObject = this.ReadCircle();
                    break;
                case DxfObjectCode.Dimension:
                    dxfObject = this.ReadDimension(isBlockEntity);
                    break;
                case DxfObjectCode.ArcDimension:
                    dxfObject = this.ReadDimension(isBlockEntity);
                    break;
                case DxfObjectCode.Ellipse:
                    dxfObject = this.ReadEllipse();
                    break;
                case DxfObjectCode.Face3d:
                    dxfObject = this.ReadFace3d();
                    break;
                case DxfObjectCode.Hatch:
                    dxfObject = this.ReadHatch();
                    break;
                case DxfObjectCode.Image:
                    dxfObject = this.ReadImage();
                    break;
                case DxfObjectCode.Insert:
                    dxfObject = this.ReadInsert(isBlockEntity);
                    break;
                case DxfObjectCode.Leader:
                    dxfObject = this.ReadLeader();
                    break;
                case DxfObjectCode.Line:
                    dxfObject = this.ReadLine();
                    break;
                case DxfObjectCode.LwPolyline:
                    dxfObject = this.ReadLwPolyline();
                    break;
                case DxfObjectCode.Mesh:
                    dxfObject = this.ReadMesh();
                    break;
                case DxfObjectCode.MLine:
                    dxfObject = this.ReadMLine();
                    break;
                case DxfObjectCode.MText:
                    dxfObject = this.ReadMText();
                    break;
                case DxfObjectCode.Point:
                    dxfObject = this.ReadPoint();
                    break;
                case DxfObjectCode.Polyline:
                    dxfObject = this.ReadPolyline();
                    break;
                case DxfObjectCode.Ray:
                    dxfObject = this.ReadRay();
                    break;
                case DxfObjectCode.Text:
                    dxfObject = this.ReadText();
                    break;
                case DxfObjectCode.Tolerance:
                    dxfObject = this.ReadTolerance();
                    break;
                case DxfObjectCode.Trace:
                    dxfObject = this.ReadTrace();
                    break;
                case DxfObjectCode.Shape:
                    dxfObject = this.ReadShape();
                    break;
                case DxfObjectCode.Solid:
                    dxfObject = this.ReadSolid();
                    break;
                case DxfObjectCode.Body:
                case DxfObjectCode.Region:
                case DxfObjectCode.Solid3D:
                    dxfObject = this.ReadAcisEntity(dxfCode);
                    break;
                case DxfObjectCode.OleFrame:
                    dxfObject = this.ReadOleFrame();
                    break;
                case DxfObjectCode.Ole2Frame:
                    dxfObject = this.ReadOle2Frame();
                    break;
                case "SECTION":
                case "SECTIONOBJECT":
                    dxfObject = this.ReadSection(dxfCode);
                    break;
                case "MULTILEADER":
                case "MLEADER":
                    dxfObject = this.ReadMultiLeader();
                    break;
                case DxfObjectCode.Light:
                    dxfObject = this.ReadLight();
                    break;
                case DxfObjectCode.Helix:
                    dxfObject = this.ReadHelix();
                    break;
                case DxfObjectCode.Spline:
                    dxfObject = this.ReadSpline();
                    break;
                case DxfObjectCode.UnderlayDgn:
                    dxfObject = this.ReadUnderlay();
                    break;
                case DxfObjectCode.UnderlayDwf:
                    dxfObject = this.ReadUnderlay();
                    break;
                case DxfObjectCode.UnderlayPdf:
                    dxfObject = this.ReadUnderlay();
                    break;
                case DxfObjectCode.Viewport:
                    dxfObject = this.ReadViewport();
                    break;
                case DxfObjectCode.XLine:
                    dxfObject = this.ReadXLine();
                    break;
                case DxfObjectCode.Wipeout:
                    dxfObject = this.ReadWipeout();
                    break;
                case DxfObjectCode.AcadTable:
                    dxfObject = this.ReadStoredTable();
                    break;
                default:
                    this.ReadUnknowData();
                    return null;
            }

            //if (dxfObject == null || string.IsNullOrEmpty(handle))
            //{
            //    return null;
            //}

            if (dxfObject == null)
            {
                return null;
            }

            // Only retained entities require an identity here. Legacy sequence records are
            // decoded by their dedicated readers and unknown skipped entities return above.
            if (string.IsNullOrEmpty(handle) || handle == "0")
                throw new FormatException("A retained DXF entity requires a nonzero common handle: " + dxfCode);
            if (duplicateHandle)
                throw new FormatException("A retained DXF entity repeats its common handle: " + dxfCode);
            dxfObject.Handle = handle;
            this.RecordSourceObject(dxfObject, source);

            if (dxfObject is EntityObject entity)
            {
                entity.Layer = layer;
                entity.Color = color;
                entity.Linetype = linetype;
                entity.Lineweight = lineweight;
                entity.LinetypeScale = linetypeScale;
                entity.IsVisible = isVisible;
                entity.Transparency = transparency;
                entity.ColorName = commonData.ColorName;
                entity.ShadowMode = commonData.ShadowMode;
                entity.ProxyGraphics = commonData.ProxyGraphics;
                entity.MaterialHandle = commonData.MaterialHandle;
                entity.PlotStyleNameType = commonData.PlotStyleNameType;
                entity.PlotStyleNameHandle = commonData.PlotStyleNameHandle;
            }

            if (dxfObject is AttributeDefinition attDef)
            {
                attDef.Layer = layer;
                attDef.Color = color;
                attDef.Linetype = linetype;
                attDef.Lineweight = lineweight;
                attDef.LinetypeScale = linetypeScale;
                attDef.IsVisible = isVisible;
                attDef.Transparency = transparency;
                attDef.ColorName = commonData.ColorName;
                attDef.ShadowMode = commonData.ShadowMode;
                attDef.ProxyGraphics = commonData.ProxyGraphics;
                attDef.MaterialHandle = commonData.MaterialHandle;
                attDef.PlotStyleNameType = commonData.PlotStyleNameType;
                attDef.PlotStyleNameHandle = commonData.PlotStyleNameHandle;
            }

            // the entities list will be processed at the end
            // entities that belong to a block definition are added at the same time of the block 
            if (!isBlockEntity)
            {
                if (owner == null && isPaperSpace && this.blockRecords.TryGetValue(Block.DefaultPaperSpaceName, out BlockRecord psRecord))
                {
                    owner = psRecord.Handle;
                }
                this.entityList.Add(dxfObject, owner);
            }

            return dxfObject;
        }

        private Wipeout ReadWipeout()
        {
            Vector3 position = Vector3.Zero;
            Vector3 u = Vector3.UnitX;
            Vector3 v = Vector3.UnitY;
            ClippingBoundaryType boundaryType = ClippingBoundaryType.Rectangular;
            double x = 0.0;
            double imageHeight = 1.0;
            bool clipModeInverted = false;
            List<Vector2> vertexes = new List<Vector2>();
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.Wipeout || marker == SubclassMarker.RasterImage;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        u.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        u.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        u.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        v.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        v.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        v.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        imageHeight = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 71:
                        boundaryType = (ClippingBoundaryType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 91:
                        // we cannot rely in this information it may or may not appear
                        this.chunk.Next();
                        break;
                    case 14:
                        x = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        vertexes.Add(new Vector2(x, this.chunk.ReadDouble()));
                        this.chunk.Next();
                        break;
                    case 290:
                        clipModeInverted = this.chunk.ReadBool();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (double.IsNaN(imageHeight) || double.IsInfinity(imageHeight) || imageHeight <= 0.0)
                throw new FormatException("A WIPEOUT requires a finite positive image height.");
            if (boundaryType != ClippingBoundaryType.Rectangular && boundaryType != ClippingBoundaryType.Polygonal)
                throw new FormatException("Unrecognized WIPEOUT clipping boundary type.");

            // A repeated closing corner is optional on input, not an arbitrary
            // final vertex to discard. Retain an unclosed polygon's last corner.
            if (boundaryType == ClippingBoundaryType.Polygonal && vertexes.Count > 1 &&
                vertexes[0].X == vertexes[vertexes.Count - 1].X && vertexes[0].Y == vertexes[vertexes.Count - 1].Y)
                vertexes.RemoveAt(vertexes.Count - 1);
            if (boundaryType == ClippingBoundaryType.Rectangular && vertexes.Count != 2)
                throw new FormatException("A rectangular WIPEOUT requires two opposite pixel corners.");

            // Pixel clipping coordinates start at the top-left; U and V are WCS
            // vectors. Do not reduce them to a single scale or average their Z
            // components with the insertion point to infer an elevation.
            for (int i = 0; i < vertexes.Count; i++)
                vertexes[i] = new Vector2(vertexes[i].X + 0.5, imageHeight - 0.5 - vertexes[i].Y);
            ClippingBoundary clippingBoundary = boundaryType == ClippingBoundaryType.Rectangular
                ? new ClippingBoundary(vertexes[0], vertexes[1]) : new ClippingBoundary(vertexes);
            Wipeout entity = new Wipeout(clippingBoundary)
            {
                ClipModeInverted = clipModeInverted
            };
            entity.TransformBy(new Matrix3(u.X, v.X, 0.0, u.Y, v.Y, 0.0, u.Z, v.Z, 0.0), position);

            entity.XData.AddRange(xData);

            return entity;
        }

        private Underlay ReadUnderlay()
        {
            string underlayDefHandle = null;
            Vector3 position = Vector3.Zero;
            Vector3 scale = new Vector3(1.0);
            double rotation = 0.0;
            Vector3 normal = Vector3.UnitZ;
            UnderlayDisplayFlags displayOptions = UnderlayDisplayFlags.ShowUnderlay;
            short contrast = 100;
            short fade = 0;
            Vector2 clippingVertex = Vector2.Zero;
            List<Vector2> clippingVertexes = new List<Vector2>();
            ClippingBoundary clippingBoundary;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.Underlay ||
                                     marker == "AcDbDgnReference" ||
                                     marker == "AcDbDwfReference" ||
                                     marker == "AcDbPdfReference";
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        scale.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 42:
                        scale.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 43:
                        scale.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 340:
                        underlayDefHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 280:
                        displayOptions = (UnderlayDisplayFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 281:
                        contrast = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 282:
                        fade = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 11:
                        clippingVertex = new Vector2();
                        clippingVertex.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        clippingVertex.Y = this.chunk.ReadDouble();
                        clippingVertexes.Add(clippingVertex);
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            Vector3 wcsPosition = MathHelper.Transform(position, normal, CoordinateSystem.Object, CoordinateSystem.World);
            if (clippingVertexes.Count < 2)
            {
                clippingBoundary = null;
            }
            else if (clippingVertexes.Count == 2)
            {
                clippingBoundary = new ClippingBoundary(clippingVertexes[0], clippingVertexes[1]);
            }
            else
            {
                clippingBoundary = new ClippingBoundary(clippingVertexes);
            }

            if (contrast < 20) contrast = 20;
            else if (contrast > 100) contrast = 100;
            if (fade < 0) fade = 0;
            else if (fade > 80) fade = 80;

            Underlay underlay = new Underlay
            {
                Position = wcsPosition,
                Normal = normal,
                Rotation = rotation,
                DisplayOptions = displayOptions,
                Contrast = contrast,
                Fade = fade,
                ClippingBoundary = clippingBoundary
            };

            // Hydration preserves stored scalars, including degenerate finite zero
            // scales. Public editing admission is intentionally separate.
            underlay.SetScaleFromDxf(scale);
            underlay.XData.AddRange(xData);

            if (string.IsNullOrEmpty(underlayDefHandle) || underlayDefHandle == "0")
            {
                return null;
            }

            this.underlayToDefinitionHandles.Add(underlay, underlayDefHandle);

            return underlay;
        }

        private Tolerance ReadTolerance()
        {
            DimensionStyle style = DimensionStyle.Default;
            Vector3 position = Vector3.Zero;
            string value = string.Empty;
            Vector3 normal = Vector3.UnitZ;
            Vector3 xAxis = Vector3.UnitX;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Tolerance;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 3:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.DimStyle;
                        }
                        style = this.GetDimensionStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1:
                        value = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        xAxis.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        xAxis.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        xAxis.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            xAxis = MathHelper.Transform(xAxis, normal, CoordinateSystem.World, CoordinateSystem.Object);
            double rotation = Vector2.Angle(new Vector2(xAxis.X, xAxis.Y));

            if (!Tolerance.TryParseStringRepresentation(value, out Tolerance entity))
            {
                // if there is a problem creating the Tolerance entity from the string data, remove it
                return null;
            }

            entity.Style = style;
            entity.TextHeight = style.TextHeight;
            entity.Position = position;
            entity.Rotation = rotation * MathHelper.RadToDeg;
            entity.Normal = normal;
            entity.XData.AddRange(xData);

            // here is where DXF stores the tolerance text height
            if (entity.XData.TryGetValue(ApplicationRegistry.DefaultName, out XData heightXData))
            {
                double textHeight = this.ReadToleranceTextHeightXData(heightXData);
                if (textHeight > 0)
                {
                    entity.TextHeight = textHeight;
                }
            }

            return entity;
        }

        private double ReadToleranceTextHeightXData(XData xData)
        {
            double textHeight = -1;
            using (IEnumerator<XDataRecord> records = DimensionStyleXData.ForReading(xData.XDataRecord, true).GetEnumerator())
            {
                while (records.MoveNext())
                {
                    XDataRecord data = records.Current;
                    if (data == null)
                    {
                        return textHeight;
                    }

                    // the tolerance text height are stored under the string "DSTYLE"
                    if (data.Code == XDataCode.String && string.Equals((string) data.Value, "DSTYLE", StringComparison.OrdinalIgnoreCase))
                    {
                        if (records.MoveNext())
                        {
                            data = records.Current;
                            if (data == null)
                            {
                                return textHeight;
                            }
                        }
                        else
                        {
                            return textHeight; // premature end
                        }

                        // all style overrides are enclosed between XDataCode.ControlString "{" and "}"
                        if (data.Code != XDataCode.ControlString || (string) data.Value != "{")
                        {
                            return textHeight; // premature end
                        }

                        if (records.MoveNext())
                        {
                            data = records.Current;
                            if (data == null)
                            {
                                return textHeight;
                            }
                        }
                        else
                        {
                            return textHeight; // premature end
                        }

                        while (!(data.Code == XDataCode.ControlString && (string) data.Value == "}"))
                        {
                            if (data.Code != XDataCode.Int16)
                            {
                                return textHeight;
                            }

                            short textHeightCode = (short) data.Value;
                            if (records.MoveNext())
                            {
                                data = records.Current;
                                if (data == null)
                                {
                                    return textHeight;
                                }
                            }
                            else
                            {
                                return textHeight; // premature end
                            }

                            //the xData overrides must be read in pairs.
                            //the first is the dimension style property to override, the second is the new value
                            switch (textHeightCode)
                            {
                                case 140:
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return textHeight; // premature end
                                    }
                                    textHeight = (double) data.Value;
                                    break;
                            }

                            if (records.MoveNext())
                            {
                                data = records.Current;
                                if (data == null)
                                {
                                    return textHeight;
                                }
                            }
                            else
                            {
                                return textHeight; // premature end
                            }
                        }
                    }
                }
            }

            return textHeight;
        }

        private Leader ReadLeader()
        {
            DimensionStyle style = DimensionStyle.Default;
            bool showArrowhead = true;
            LeaderPathType path = LeaderPathType.StraightLineSegments;
            bool hasHookline = false;
            short hooklineDirection = 0;
            double? annotationHeight = null;
            double? annotationWidth = null;
            List<Vector3> wcsVertexes = new List<Vector3>();
            AciColor lineColor = AciColor.ByLayer;
            string annotation = string.Empty;
            Vector3 normal = Vector3.UnitZ;
            Vector3 offset = Vector3.Zero;
            Vector3 blockOffset = Vector3.Zero;
            bool hasBlockOffset = false;
            Vector3 direction = Vector3.UnitX;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Leader;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 3:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.DimStyle;
                        }
                        style = this.GetDimensionStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 71:
                        showArrowhead = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 72:
                        path = (LeaderPathType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        this.chunk.Next();
                        break;
                    case 74:
                        hooklineDirection = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 75:
                        hasHookline = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 40:
                        annotationHeight = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        annotationWidth = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 76:
                        this.chunk.Next();
                        break;
                    case 77:
                        lineColor = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        this.chunk.Next();
                        break;
                    case 10:
                        wcsVertexes.AddRange(this.ReadLeaderVertexes());
                        break;
                    case 340:
                        annotation = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 211:
                        direction.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 221:
                        direction.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 231:
                        direction.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 212:
                        blockOffset.X = this.chunk.ReadDouble();
                        hasBlockOffset = true;
                        this.chunk.Next();
                        break;
                    case 222:
                        blockOffset.Y = this.chunk.ReadDouble();
                        hasBlockOffset = true;
                        this.chunk.Next();
                        break;
                    case 232:
                        blockOffset.Z = this.chunk.ReadDouble();
                        hasBlockOffset = true;
                        this.chunk.Next();
                        break;
                    case 213:
                        offset.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 223:
                        offset.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 233:
                        offset.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (wcsVertexes == null)
            {
                return null;
            }
            if (wcsVertexes.Count < 2)
            {
                return null;
            }

            List<Vector2> vertexes = MathHelper.Transform(wcsVertexes, normal, out double elevation);

            Vector2 ocsOffset = MathHelper.Transform(offset, normal, out _);
            Vector2 ocsDirection = MathHelper.Transform(direction, normal, out _);

            Leader leader = new Leader(vertexes, style, hasHookline)
            {
                ShowArrowhead = showArrowhead,
                PathType = path,
                HooklineDirection = hooklineDirection,
                AnnotationHeight = annotationHeight,
                AnnotationWidth = annotationWidth,
                BlockOffset = hasBlockOffset ? (Vector3?) blockOffset : null,
                LineColor = lineColor,
                Elevation = elevation,
                Normal = normal,
                Offset = ocsOffset,
                Direction = ocsDirection
            };

            leader.XData.AddRange(xData);

            // this is for post-processing, the annotation entity might appear after the leader
            this.leaderAnnotation.Add(leader, annotation);

            return leader;
        }

        private List<Vector3> ReadLeaderVertexes()
        {
            List<Vector3> vertexes = new List<Vector3>();
            while (this.chunk.Code == 10)
            {
                Vector3 vertex = Vector3.Zero;
                vertex.X = this.chunk.ReadDouble();
                this.chunk.Next();
                if (this.chunk.Code == 20)
                {
                    vertex.Y = this.chunk.ReadDouble();
                    this.chunk.Next();
                }
                if (this.chunk.Code == 30)
                {
                    vertex.Z = this.chunk.ReadDouble();
                    this.chunk.Next();
                }
                vertexes.Add(vertex);
            }
            return vertexes;
        }

        private Mesh ReadMesh()
        {
            int subdivisionLevel = 0;
            bool blendCrease = false;
            bool creaseListRead = false, publicSubclass = true, xdataStarted = false;
            bool versionRead = false, blendRead = false, subdivisionRead = false, overrideDeclarationRead = false;
            int privateDepth = 0;
            List<Vector3> vertexes = null;
            List<int[]> faces = null;
            List<MeshEdge> edges = null;
            List<XData> xData = new List<XData>();

            while (this.chunk.Code != 0)
            {
                // Counted readers consume their own group 90 items, so an outer
                // group 90 declares overrides regardless of public field order.
                // Private packets and XData must not reuse codes as mesh fields.
                if (this.chunk.Code == 102)
                {
                    string control = this.chunk.ReadString();
                    if (control.StartsWith("{", StringComparison.Ordinal)) privateDepth++;
                    else if (control == "}" && privateDepth > 0) privateDepth--;
                    this.ReadNextMeshTag();
                    continue;
                }
                if (privateDepth > 0) { this.ReadNextMeshTag(); continue; }
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Mesh;
                    this.ReadNextMeshTag();
                    continue;
                }
                if (this.chunk.Code == 1001) xdataStarted = true;
                else if (!publicSubclass || xdataStarted) { this.ReadNextMeshTag(); continue; }
                switch (this.chunk.Code)
                {
                    case 10:
                    case 20:
                    case 30:
                    case 140:
                        throw this.MeshReadError(this.chunk.Code, "A mesh list item must belong to its declared counted list.");
                    case 90:
                        if (overrideDeclarationRead)
                            throw this.MeshReadError(90, "The subentity override count is declared more than once.");
                        int overrides = this.chunk.ReadInt();
                        if (overrides < 0) throw this.MeshReadError(90, "The subentity override count cannot be negative.");
                        if (overrides != 0) throw this.MeshReadError(90, "Subentity property overrides are not supported.");
                        overrideDeclarationRead = true;
                        this.ReadNextMeshTag();
                        break;
                    case 71:
                        if (versionRead) throw this.MeshReadError(71, "The mesh version is declared more than once.");
                        versionRead = true;
                        this.ReadNextMeshTag();
                        break;
                    case 72:
                        if (blendRead) throw this.MeshReadError(72, "The blend flag is declared more than once.");
                        blendRead = true;
                        short blend = this.chunk.ReadShort();
                        if (blend != 0 && blend != 1)
                            throw new InvalidDataException("MESH group 72 (Blend Crease) must be zero or one.");
                        blendCrease = blend == 1;
                        this.ReadNextMeshTag();
                        break;
                    case 91:
                        if (subdivisionRead) throw this.MeshReadError(91, "The subdivision level is declared more than once.");
                        subdivisionRead = true;
                        subdivisionLevel = this.chunk.ReadInt();
                        if (subdivisionLevel < 0 || subdivisionLevel > 255)
                            throw this.MeshReadError(91, "Subdivision level must be between zero and 255.");
                        this.ReadNextMeshTag();
                        break;
                    case 92:
                        if (vertexes != null) throw this.MeshReadError(92, "The vertex count is declared more than once.");
                        int numVertexes = this.chunk.ReadInt();
                        this.ReadNextMeshTag();
                        vertexes = this.ReadMeshVertexes(numVertexes);
                        break;
                    case 93:
                        if (faces != null) throw this.MeshReadError(93, "The face-list size is declared more than once.");
                        int sizeFaceList = this.chunk.ReadInt();
                        this.ReadNextMeshTag();
                        faces = this.ReadMeshFaces(sizeFaceList);
                        break;
                    case 94:
                        if (edges != null) throw this.MeshReadError(94, "The edge count is declared more than once.");
                        int numEdges = this.chunk.ReadInt();
                        this.ReadNextMeshTag();
                        edges = this.ReadMeshEdges(numEdges);
                        break;
                    case 95:
                        if (creaseListRead) throw this.MeshReadError(95, "The crease count is declared more than once.");
                        int numCrease = this.chunk.ReadInt();
                        this.ReadNextMeshTag();
                        if (numCrease < 0 || edges == null || numCrease != edges.Count)
                            throw this.MeshReadError(95, "The crease count must match an existing edge list.");
                        this.ReadMeshEdgeCreases(edges);
                        creaseListRead = true;
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.ReadNextMeshTag();
                        break;
                }
            }
            this.ValidateReadMeshIndices(vertexes, faces, edges);
            Mesh entity = new Mesh(vertexes, faces, edges)
            {
                SubdivisionLevel = (byte) subdivisionLevel,
                BlendCrease = blendCrease,
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private void ReadNextMeshTag()
        {
            do { this.chunk.Next(); } while (this.chunk.Code == 999);
        }

        private void RequireMeshCode(short code)
        {
            if (this.chunk.Code != code)
                throw this.MeshReadError(code, "Unexpected group " + this.chunk.Code + " in a counted list.");
        }

        private InvalidDataException MeshReadError(short code, string message)
        {
            return new InvalidDataException(string.Format(System.Globalization.CultureInfo.InvariantCulture,
                "Invalid MESH group {0} at position {1}: {2}", code, this.chunk.CurrentPosition, message));
        }

        private List<Vector3> ReadMeshVertexes(int count)
        {
            if (count < 0) throw this.MeshReadError(92, "The vertex count cannot be negative.");
            // Never reserve memory from an untrusted declared count. Grow only as tags arrive.
            List<Vector3> vertexes = new List<Vector3>();
            for (int i = 0; i < count; i++)
            {
                this.RequireMeshCode(10);
                double x = this.chunk.ReadDouble();
                this.ReadNextMeshTag();
                this.RequireMeshCode(20);
                double y = this.chunk.ReadDouble();
                this.ReadNextMeshTag();
                this.RequireMeshCode(30);
                double z = this.chunk.ReadDouble();
                this.ReadNextMeshTag();
                vertexes.Add(new Vector3(x, y, z));
            }
            return vertexes;
        }

        private List<int[]> ReadMeshFaces(int size)
        {
            if (size < 0) throw this.MeshReadError(93, "The face-list size cannot be negative.");
            List<int[]> faces = new List<int[]>();
            int remaining = size;
            while (remaining > 0)
            {
                this.RequireMeshCode(90);
                int count = this.chunk.ReadInt();
                if (count < 3 || count > remaining - 1)
                    throw this.MeshReadError(93, "Each face needs at least three indices and must fit the declared face-list size.");
                remaining--;
                this.ReadNextMeshTag();
                // A forged face size must not allocate an array before its actual indices exist.
                List<int> indices = new List<int>();
                for (int i = 0; i < count; i++)
                {
                    this.RequireMeshCode(90);
                    int index = this.chunk.ReadInt();
                    if (index < 0) throw this.MeshReadError(90, "Face vertex indices cannot be negative.");
                    indices.Add(index);
                    remaining--;
                    this.ReadNextMeshTag();
                }
                faces.Add(indices.ToArray());
            }
            return faces;
        }

        private List<MeshEdge> ReadMeshEdges(int count)
        {
            if (count < 0) throw this.MeshReadError(94, "The edge count cannot be negative.");
            List<MeshEdge> edges = new List<MeshEdge>();
            for (int i = 0; i < count; i++)
            {
                this.RequireMeshCode(90);
                int start = this.chunk.ReadInt();
                this.ReadNextMeshTag();
                this.RequireMeshCode(90);
                int end = this.chunk.ReadInt();
                if (start < 0 || end < 0) throw this.MeshReadError(90, "Edge vertex indices cannot be negative.");
                this.ReadNextMeshTag();
                edges.Add(new MeshEdge(start, end));
            }
            return edges;
        }

        private void ReadMeshEdgeCreases(IEnumerable<MeshEdge> edges)
        {
            foreach (MeshEdge edge in edges)
            {
                this.RequireMeshCode(140);
                edge.Crease = this.chunk.ReadDouble();
                this.ReadNextMeshTag();
            }
        }

        private void ValidateReadMeshIndices(List<Vector3> vertexes, List<int[]> faces, List<MeshEdge> edges)
        {
            if (vertexes == null) throw this.MeshReadError(92, "The vertex list is missing.");
            if (faces == null) throw this.MeshReadError(93, "The face list is missing.");
            foreach (int[] face in faces)
                foreach (int index in face)
                    if (index >= vertexes.Count)
                        throw this.MeshReadError(90, "A face index is outside the vertex list.");
            if (edges != null)
                foreach (MeshEdge edge in edges)
                    if (edge.StartVertexIndex >= vertexes.Count || edge.EndVertexIndex >= vertexes.Count)
                        throw this.MeshReadError(90, "An edge index is outside the vertex list.");
        }

        private Viewport ReadViewport()
        {
            Viewport viewport = new Viewport();
            var sunContext = new SunOwnerContext(SubclassMarker.Viewport);
            Vector3 center = viewport.Center;
            Vector2 viewCenter = viewport.ViewCenter;
            Vector2 snapBase = viewport.SnapBase;
            Vector2 snapSpacing = viewport.SnapSpacing;
            Vector2 gridSpacing = viewport.GridSpacing;
            Vector3 viewDirection = viewport.ViewDirection;
            Vector3 viewTarget = viewport.ViewTarget;
            Vector3 ucsOrigin = Vector3.Zero;
            Vector3 ucsXAxis = Vector3.UnitX;
            Vector3 ucsYAxis = Vector3.UnitY;
            List<Layer> frozenLayers = new List<Layer>();
            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                sunContext.Observe(this.chunk.Code, this.chunk.Value);
                if (this.chunk.Code == 1001)
                {
                    string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                    XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                    xData.Add(data);
                    continue;
                }
                if (!sunContext.IsPublic)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 361:
                        this.AddSunReference(viewport, this.chunk.ReadHex());
                        this.chunk.Next();
                        break;
                    case 10:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        viewport.Width = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        viewport.Height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 61:
                        viewport.MajorGridLines = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 63:
                        short ambientIndex = this.chunk.ReadShort();
                        if (ambientIndex >= 0 && ambientIndex <= 256 && (viewport.AmbientLightColor == null || !viewport.AmbientLightColor.UseTrueColor))
                        {
                            viewport.AmbientLightColor = SafeAciColorFromCadIndex(ambientIndex, AciColor.Default);
                        }
                        this.chunk.Next();
                        break;
                    case 68:
                        short stacking = this.chunk.ReadShort();
                        viewport.Stacking = stacking < -1 ? (short) -1 : stacking;
                        this.chunk.Next();
                        break;
                    case 69:
                        viewport.Id = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 12:
                        viewCenter.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        viewCenter.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        snapBase.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        snapBase.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        snapSpacing.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        snapSpacing.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 15:
                        gridSpacing.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        gridSpacing.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 16:
                        viewDirection.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 26:
                        viewDirection.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 36:
                        viewDirection.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 17:
                        viewTarget.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 27:
                        viewTarget.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 37:
                        viewTarget.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 42:
                        viewport.LensLength = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 43:
                        viewport.FrontClipPlane = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 44:
                        viewport.BackClipPlane = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 45:
                        viewport.ViewHeight = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        viewport.SnapAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 51:
                        viewport.TwistAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 72:
                        viewport.CircleZoomPercent = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 331:
                        // we will post process the frozen layers after the viewport is added to the document
                        if (this.doc.GetObjectByHandle(this.chunk.ReadHex()) is Layer frozenLayer)
                        {
                            frozenLayers.Add(frozenLayer);
                        }
                        this.chunk.Next();
                        break;
                    case 90:
                        viewport.Status = (ViewportStatusFlags) this.chunk.ReadInt();
                        this.chunk.Next();
                        break;
                    case 340:
                        // we will post process the clipping boundary in case it has been defined before the viewport
                        this.viewports[viewport] = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 110:
                        ucsOrigin.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 120:
                        ucsOrigin.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 130:
                        ucsOrigin.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 111:
                        ucsXAxis.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 121:
                        ucsXAxis.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 131:
                        ucsXAxis.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 112:
                        ucsYAxis.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 122:
                        ucsYAxis.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 132:
                        ucsYAxis.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 146:
                        viewport.Elevation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1:
                        viewport.PlotStyleSheet = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 71:
                        viewport.UcsPerViewport = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 74:
                        viewport.DisplayUcsIconAtOrigin = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 79:
                        viewport.UcsOrthographicType = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 345:
                        viewport.NamedUcsHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 346:
                        viewport.BaseUcsHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 281:
                        viewport.RenderMode = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 170:
                        viewport.ShadePlotMode = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 333:
                        viewport.ShadePlotHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 332:
                        viewport.BackgroundHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 348:
                        viewport.VisualStyleHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 292:
                        viewport.DefaultLightingOn = this.chunk.ReadBool();
                        this.chunk.Next();
                        break;
                    case 282:
                        viewport.DefaultLightingType = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 141:
                        viewport.Brightness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 142:
                        viewport.Contrast = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 421:
                        viewport.AmbientLightColor = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 431:
                        viewport.AmbientLightColorName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            viewport.Center = center;
            viewport.ViewCenter = viewCenter;
            viewport.SnapBase = snapBase;
            viewport.SnapSpacing = snapSpacing;
            viewport.GridSpacing = gridSpacing;
            viewport.ViewDirection = viewDirection;
            viewport.ViewTarget = viewTarget;
            viewport.UcsOrigin = ucsOrigin;
            viewport.UcsXAxis = ucsXAxis;
            viewport.UcsYAxis = ucsYAxis;
            viewport.XData.AddRange(xData);

            this.viewportFrozenLayers.Add(viewport, frozenLayers);

            return viewport;
        }

        private Image ReadImage()
        {
            Vector3 position = Vector3.Zero;
            Vector3 u = Vector3.Zero;
            Vector3 v = Vector3.Zero;
            double width = 1.0;
            double height = 1.0;
            string imageDefHandle = string.Empty;
            ImageDisplayFlags displayOptions = ImageDisplayFlags.ShowImage | ImageDisplayFlags.ShowImageWhenNotAlignedWithScreen | ImageDisplayFlags.UseClippingBoundary;
            bool clipping = false;
            bool clipModeInverted = false;
            short brightness = 50;
            short contrast = 50;
            short fade = 0;
            double x = 0.0;
            List<Vector2> vertexes = new List<Vector2>();
            ClippingBoundaryType boundaryType = ClippingBoundaryType.Rectangular;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.RasterImage;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        u.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        u.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        u.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        v.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        v.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        v.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        width = Math.Abs(this.chunk.ReadDouble()); // just in case, the image width must be always positive
                        this.chunk.Next();
                        break;
                    case 23:
                        height = Math.Abs(this.chunk.ReadDouble()); // just in case, the image height must be always positive
                        this.chunk.Next();
                        break;
                    case 340:
                        imageDefHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 70:
                        displayOptions = (ImageDisplayFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 280:
                        clipping = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 281:
                        brightness = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 282:
                        contrast = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 283:
                        fade = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        boundaryType = (ClippingBoundaryType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 91:
                        // we cannot rely in this information it might or might not appear
                        this.chunk.Next();
                        break;
                    case 14:
                        x = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        vertexes.Add(new Vector2(x, this.chunk.ReadDouble()));
                        this.chunk.Next();
                        break;
                    case 290:
                        clipModeInverted = this.chunk.ReadBool();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (Vector3.Equals(Vector3.Zero, u, 0.0) || Vector3.Equals(Vector3.Zero, v, 0.0) || width <= 0.0 || height <= 0.0) return null;

            Vector3 normal = Vector3.CrossProduct(u, v);
            if (Vector3.Equals(Vector3.Zero, normal, 0.0)) return null;
            List<Vector3> uvOCS = MathHelper.Transform(new [] {u, v}, normal, CoordinateSystem.World, CoordinateSystem.Object);
            //double rotation = Vector2.Angle(new Vector2(uOCS.X, uOCS.Y))*MathHelper.RadToDeg;
            double uLength = u.Modulus();
            double vLength = v.Modulus();
            if (width * uLength <= 0.0 || height * vLength <= 0.0) return null;

            if (brightness < 0) brightness = 0; else if (brightness > 100) brightness = 100;
            if (contrast < 0) contrast = 0; else if (contrast > 100) contrast = 100;
            if (fade < 0) fade = 0; else if (fade > 100) fade = 100;

            // for polygonal boundaries the last vertex is equal to the first, we will remove it
            if (boundaryType == ClippingBoundaryType.Polygonal && vertexes.Count > 1 && vertexes[0].Equals(vertexes[vertexes.Count - 1], 1e-12))
            {
                vertexes.RemoveAt(vertexes.Count - 1);
            }

            for (int i = 0; i < vertexes.Count; i++)
            {
                double vx = vertexes[i].X + 0.5;
                double vy = vertexes[i].Y + 0.5;
                vertexes[i] = new Vector2(vx, vy);
            }

            ClippingBoundary clippingBoundary;
            if (boundaryType == ClippingBoundaryType.Rectangular)
            {
                clippingBoundary = vertexes.Count >= 2
                    ? new ClippingBoundary(vertexes[0], vertexes[1])
                    : new ClippingBoundary(Vector2.Zero, new Vector2(Math.Max(width, 1.0), Math.Max(height, 1.0)));
            }
            else
            {
                clippingBoundary = vertexes.Count >= 3
                    ? new ClippingBoundary(vertexes)
                    : new ClippingBoundary(Vector2.Zero, new Vector2(Math.Max(width, 1.0), Math.Max(height, 1.0)));
            }

            Image image = new Image
            {
                Width = width*uLength,
                Height = height*vLength,
                Position = position,
                Normal = normal,
                Uvector = new Vector2(uvOCS[0].X, uvOCS[0].Y),
                Vvector = new Vector2(uvOCS[1].X, uvOCS[1].Y),
                //Rotation = rotation,
                DisplayOptions = displayOptions,
                Clipping = clipping,
                ClipModeInverted = clipModeInverted,
                Brightness = brightness,
                Contrast = contrast,
                Fade = fade,
                ClippingBoundary = clippingBoundary
            };

            image.XData.AddRange(xData);

            if (string.IsNullOrEmpty(imageDefHandle) || imageDefHandle == "0")
            {
                return null;
            }

            this.imgToImgDefHandles.Add(image, imageDefHandle);

            return image;
        }

        private Arc ReadArc()
        {
            Vector3 center = Vector3.Zero;
            double radius = 1.0;
            double startAngle = 0.0;
            double endAngle = 180.0;
            double thickness = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.Circle || marker == SubclassMarker.Arc;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        radius = this.chunk.ReadDouble();
                        if (radius <= 0)
                            radius = 1.0;
                        this.chunk.Next();
                        break;
                    case 50:
                        startAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 51:
                        endAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // this is just an example of the stupid DXF way of doing things, while an ellipse the center is given in world coordinates,
            // the center of an arc is given in object coordinates (different rules for the same concept).
            // It is a lot more intuitive to give the center in world coordinates and then define the orientation with the normal.
            Vector3 wcsCenter = MathHelper.Transform(center, normal, CoordinateSystem.Object, CoordinateSystem.World);
            Arc entity = new Arc
            {
                Center = wcsCenter,
                Radius = radius,
                StartAngle = startAngle,
                EndAngle = endAngle,
                Thickness = thickness,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Circle ReadCircle()
        {
            Vector3 center = Vector3.Zero;
            double radius = 1.0;
            double thickness = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Circle;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        radius = this.chunk.ReadDouble();
                        if (radius <= 0)
                            radius = 1.0;
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // this is just an example of the DXF way of doing things, while an ellipse the center is given in world coordinates,
            // the center of a circle is given in object coordinates (different rules for the same concept).
            Vector3 wcsCenter = MathHelper.Transform(center, normal, CoordinateSystem.Object, CoordinateSystem.World);

            Circle entity = new Circle
            {
                Center = wcsCenter,
                Radius = radius,
                Thickness = thickness,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Dimension ReadDimension(bool isBlockEntity)
        {
            string drawingBlockName = string.Empty;
            string subclassMarker = string.Empty;
            Block drawingBlock = null;
            Vector3 defPoint = Vector3.Zero;
            Vector3 midtxtPoint = Vector3.Zero;
            Vector3 normal = Vector3.UnitZ;
            DimensionTypeFlags dimType = DimensionTypeFlags.Linear;
            MTextAttachmentPoint attachmentPoint = MTextAttachmentPoint.BottomCenter;
            MTextLineSpacingStyle lineSpacingStyle = MTextLineSpacingStyle.AtLeast;
            DimensionStyle style = DimensionStyle.Default;
            double lineSpacingFactor = 1.0;
            bool dimInfo = false;
            double dimRot = 0.0;
            double horizontalDirection = 0.0;
            double textRotation = 0.0;
            string userText = null;
            bool userTextPosition = false;
            bool publicSubclass = true;

            this.chunk.Next();
            while (!dimInfo)
            {
                if (this.chunk.Code == 0)
                {
                    // Unrecognized or missing dimension subclass; stop at the next entity boundary.
                    return null;
                }
                if (this.chunk.Code == 100)
                {
                    subclassMarker = this.chunk.ReadString();
                    if (subclassMarker == SubclassMarker.AlignedDimension ||
                        subclassMarker == SubclassMarker.LinearDimension ||
                        subclassMarker == SubclassMarker.RadialDimension ||
                        subclassMarker == SubclassMarker.DiametricDimension ||
                        subclassMarker == SubclassMarker.Angular3PointDimension ||
                        subclassMarker == SubclassMarker.Angular2LineDimension ||
                        subclassMarker == SubclassMarker.OrdinateDimension ||
                        subclassMarker == SubclassMarker.ArcDimension)
                    {
                        // we have finished reading the basic dimension info
                        dimInfo = true;
                        this.chunk.Next();
                        break;
                    }
                    publicSubclass = subclassMarker == SubclassMarker.Dimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 1:
                        userText = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        // Group 1 is literal text: exactly one blank suppresses the label.
                        // Other whitespace is user content, not the default measurement.
                        this.chunk.Next();
                        break;
                    case 2:
                        drawingBlockName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!isBlockEntity)
                        {
                            drawingBlock = this.GetBlock(drawingBlockName);
                        }
                        this.chunk.Next();
                        break;
                    case 3:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.DimStyle;
                        }
                        style = this.GetDimensionStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 10:
                        defPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        defPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        defPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        midtxtPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        midtxtPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        midtxtPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 70:
                        dimType = (DimensionTypeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        attachmentPoint = (MTextAttachmentPoint) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        lineSpacingStyle = (MTextLineSpacingStyle) this.chunk.ReadShort();
                        if (lineSpacingStyle == MTextLineSpacingStyle.Default || lineSpacingStyle == MTextLineSpacingStyle.Multiple)
                        {
                            lineSpacingStyle = MTextLineSpacingStyle.AtLeast;
                        }
                        this.chunk.Next();
                        break;
                    case 41:
                        lineSpacingFactor = this.chunk.ReadDouble();
                        if (lineSpacingFactor < 0.25 || lineSpacingFactor > 4.0)
                        {
                            lineSpacingFactor = 1.0;
                        }
                        this.chunk.Next();
                        break;
                    case 51:
                        horizontalDirection = this.chunk.ReadDouble();
                        dimRot = 360.0 - horizontalDirection;
                        this.chunk.Next();
                        break;
                    case 53:
                        textRotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // this is the result of the way the DXF use the DimensionTypeFlag enumeration, it is a mixture of a regular enumeration with flags
            DimensionTypeFlags type = (DimensionTypeFlags)((short)dimType & 0x07);
            OrdinateDimensionAxis axis = dimType.HasFlag(DimensionTypeFlags.OrdinateType)
                ? OrdinateDimensionAxis.X
                : OrdinateDimensionAxis.Y;
            userTextPosition = dimType.HasFlag(DimensionTypeFlags.UserTextPosition);

            Dimension dim;
            switch (subclassMarker)
            {
                case SubclassMarker.AlignedDimension:
                    // Rotated dimensions share the aligned base subclass. The decoded
                    // group 70 type selects the parser before its reference points are consumed.
                    dim = type == DimensionTypeFlags.Linear
                        ? (Dimension)this.ReadLinearDimension(defPoint, ref normal)
                        : this.ReadAlignedDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.LinearDimension:
                    dim = this.ReadLinearDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.RadialDimension:
                    dim = this.ReadRadialDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.DiametricDimension:
                    dim = this.ReadDiametricDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.Angular3PointDimension:
                    dim = this.ReadAngular3PointDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.Angular2LineDimension:
                    dim = this.ReadAngular2LineDimension(defPoint, ref normal);
                    break;
                case SubclassMarker.OrdinateDimension:
                    dim = this.ReadOrdinateDimension(defPoint, axis, ref normal, dimRot);
                    break;
                case SubclassMarker.ArcDimension:
                    dim = this.ReadArcLengthDimension(defPoint, ref normal);
                    break;
                default:
                    throw new ArgumentException(string.Format("The dimension type: {0} is not implemented or unknown.", type));
            }

            if (dim != null)
            {
                dim.Style = style;
                dim.Block = drawingBlock;
                dim.TextReferencePoint = new Vector2(midtxtPoint.X, midtxtPoint.Y);
                dim.TextPositionManuallySet = userTextPosition;
                dim.AttachmentPoint = attachmentPoint;
                dim.LineSpacingStyle = lineSpacingStyle;
                dim.LineSpacingFactor = lineSpacingFactor;
                dim.Normal = normal;
                dim.TextRotation = textRotation;
                dim.HorizontalDirection = horizontalDirection;
                dim.UserText = userText;

                if (isBlockEntity)
                {
                    this.nestedDimensions.Add(dim, drawingBlockName);
                }
            }

            return dim;
        }

        private List<DimensionStyleOverride> ReadDimensionStyleOverrideXData(XData xDataOverrides, DimensionStyle baseStyle)
        {
            List<DimensionStyleOverride> overrides = new List<DimensionStyleOverride>();
            
            bool[] suppress;

            short dimtfill = -1;
            AciColor dimtfillclrt = null;
            short dimzin = -1;
            short dimazin = -1;

            short dimaltu = -1;
            short dimaltz = -1;

            short dimtol = -1;
            short dimlim = -1;
            double dimtm = DimensionToleranceSettings.Lower(baseStyle.Tolerances);
            double dimtp = baseStyle.Tolerances.UpperLimit;
            bool hasToleranceValue = false;
            short dimtzin = -1;
            short dimalttz = -1;

            bool dimsah = true;
            string handleDimblk = string.Empty;
            string handleDimblk1 = string.Empty;
            string handleDimblk2 = string.Empty;

            using (IEnumerator<XDataRecord> records = DimensionStyleXData.ForReading(xDataOverrides.XDataRecord).GetEnumerator())
            {
                while (records.MoveNext())
                {
                    XDataRecord data = records.Current;

                    // the dimension style overrides are stored under the string "DSTYLE"
                    if (data.Code == XDataCode.String && string.Equals((string) data.Value, "DSTYLE", StringComparison.OrdinalIgnoreCase))
                    {
                        if (records.MoveNext())
                        {
                            data = records.Current;
                        }
                        else
                        {
                            return overrides; // premature end
                        }

                        // all style overrides are enclosed between XDataCode.ControlString "{" and "}"
                        if (data.Code != XDataCode.ControlString || (string) data.Value != "{")
                        {
                            return overrides; // premature end
                        }

                        if (records.MoveNext())
                        {
                            data = records.Current;
                        }
                        else
                        {
                            return overrides; // premature end
                        }

                        while (!(data.Code == XDataCode.ControlString && (string)data.Value == "}"))
                        {
                            if (data.Code != XDataCode.Int16)
                            {
                                return overrides;
                            }
                            short styleOverrideCode = (short)data.Value;
                            if (records.MoveNext())
                            {
                                data = records.Current;
                            }
                            else
                            {
                                return overrides; // premature end
                            }

                            //the xData overrides must be read in pairs.
                            //the first is the dimension style property to override, the second is the new value
                            switch (styleOverrideCode)
                            {
                                case 3: // DIMPOST
                                    if (data.Code != XDataCode.String)
                                    {
                                        return overrides; // premature end
                                    }

                                    string dimpost = this.DecodeEncodedNonAsciiCharacters((string) data.Value);
                                    string[] textPrefixSuffix = GetDimStylePrefixAndSuffix(dimpost, '<', '>');
                                    // The stored pair overrides both components, including empty values.
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimPrefix, textPrefixSuffix[0]));
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimSuffix, textPrefixSuffix[1]));

                                    break;
                                case 4: // DIMAPOST
                                    if (data.Code != XDataCode.String)
                                    {
                                        return overrides; // premature end
                                    }

                                    string dimapost = this.DecodeEncodedNonAsciiCharacters((string) data.Value);
                                    string[] altTextPrefixSuffix = GetDimStylePrefixAndSuffix(dimapost, '[', ']');
                                    // The stored pair overrides both components, including empty values.
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsPrefix, altTextPrefixSuffix[0]));
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsSuffix, altTextPrefixSuffix[1]));

                                    break;
                                case 40: // DIMSCALE
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimScaleOverall, (double) data.Value));
                                    break;
                                case 41: // DIMASZ:
                                    if (data.Code != XDataCode.Real)
                                        return overrides; // premature end
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ArrowSize, (double) data.Value));
                                    break;
                                case 42: // DIMEXO
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineOffset, (double) data.Value));
                                    break;
                                case 43: // DIMDLI
                                    // not used in overrides
                                    break;
                                case 44: // DIMEXE
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineExtend, (double) data.Value));
                                    break;
                                case 45: // DIMRND
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimRoundoff, (double) data.Value));
                                    break;
                                case 46: // DIMDLE
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLineExtend, (double) data.Value));
                                    break;
                                case 47: // DIMTP
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtp = (double) data.Value;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesUpperLimit, dimtp));
                                    hasToleranceValue = true;
                                    break;
                                case 48: // DIMTM
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtm = (double) data.Value;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesLowerLimit, dimtm));
                                    hasToleranceValue = true;
                                    break;
                                case 49: // DIMFXL
                                    if (data.Code != XDataCode.Real)
                                        return overrides; // premature end
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineFixedLength, (double) data.Value));
                                    break;
                                case 69: // DIMTFILL
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtfill = (short) data.Value;
                                    break;
                                case 70: // DIMTFILLCLRT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtfillclrt = SafeAciColorFromCadIndex((short) data.Value, AciColor.ByBlock);
                                    break;
                                case 71: // DIMTOLL
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtol = (short) data.Value;
                                    break;
                                case 72: // DIMLIN
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimlim = (short) data.Value;
                                    break;
                                case 73: // DIMTIH
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextInsideAlign, (short) data.Value != 0));
                                    break;
                                case 74: // DIMTOH
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextOutsideAlign, (short) data.Value != 0));
                                    break;
                                case 75: // DIMSE1
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLine1Off, (short) data.Value != 0));
                                    break;
                                case 76: // DIMSE2
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLine2Off, (short) data.Value != 0));
                                    break;
                                case 77: // DIMTAD
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextVerticalPlacement, (DimensionStyleTextVerticalPlacement) (short) data.Value));
                                    break;
                                case 78: // DIMZIN
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimzin = (short) data.Value;
                                    break;
                                case 79: // DIMAZIN
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimazin = (short) data.Value;
                                    break;
                                case 140: // DIMTXT
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextHeight, (double) data.Value));
                                    break;
                                case 141: // DIMCEN
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.CenterMarkSize, (double) data.Value));
                                    break;
                                case 142: // DIMTSZ
                                    if (data.Code != XDataCode.Real) return overrides;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TickSize, (double) data.Value));
                                    break;
                                case 143: // DIMALTF
                                    if (data.Code != XDataCode.Real)
                                        return overrides; // premature end
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsMultiplier, (double) data.Value));
                                    break;
                                case 144: // DIMLFAC:
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimScaleLinear, (double) data.Value));
                                    break;
                                case 145: // DIMTVP
                                    if (data.Code != XDataCode.Real) return overrides;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextVerticalPosition, (double) data.Value));
                                    break;
                                case 146: // DIMTFAC
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextFractionHeightScale, (double) data.Value));
                                    break;
                                case 147: // DIMGAP
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextOffset, (double) data.Value));
                                    break;
                                case 148: // DIMALTRND
                                    if (data.Code != XDataCode.Real)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsRoundoff, (double) data.Value));
                                    break;
                                case 170: // DIMALT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsEnabled, (short) data.Value != 0));
                                    break;
                                case 171: // DIMALTD
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthPrecision, (short) data.Value));
                                    break;
                                case 172: // DIMTOFL
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FitDimLineForce, (short) data.Value != 0));
                                    break;
                                case 173: // DIMSAH
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }
                                    dimsah = (short) data.Value != 0;
                                    break;
                                case 174: // DIMTIX
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FitTextInside, (short) data.Value != 0));
                                    break;
                                case 175: // DIMSOXD
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FitDimLineInside, (short) data.Value == 0));
                                    break;
                                case 176: // DIMCLRD:
                                    if (data.Code != XDataCode.Int16)
                                        return overrides; // premature end
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLineColor, SafeAciColorFromCadIndex((short) data.Value, AciColor.ByBlock)));
                                    break;
                                case 177: // DIMCLRE
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineColor, SafeAciColorFromCadIndex((short) data.Value, AciColor.ByBlock)));
                                    break;
                                case 178: // DIMCLRT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextColor, SafeAciColorFromCadIndex((short) data.Value, AciColor.ByBlock)));
                                    break;
                                case 179: // DIMADEC
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AngularPrecision, (short) data.Value));
                                    break;
                                case 271: // DIMDEC
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.LengthPrecision, (short) data.Value));
                                    break;
                                case 272: // DIMTDEC
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesPrecision, (short) data.Value));
                                    break;
                                case 273: // DIMALTU
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimaltu = (short) data.Value;
                                    break;
                                case 274: // DIMALTTD
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesAlternatePrecision, (short) data.Value));
                                    break;
                                case 275: // DIMAUNIT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimAngularUnits, (AngleUnitType) (short) data.Value));
                                    break;
                                case 276: // DIMFRAC
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FractionalType, (FractionFormatType) (short) data.Value));
                                    break;
                                case 277: // DIMLUNIT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLengthUnits, (LinearUnitType) (short) data.Value));
                                    break;
                                case 278: // DIMDSEP
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    short overrideSepCode = (short) data.Value;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DecimalSeparator, overrideSepCode == 0 ? '.' : (char) overrideSepCode));
                                    break;
                                case 279: // DIMTMOVE
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FitTextMove, (DimensionStyleFitTextMove) (short) data.Value));
                                    break;
                                case 280: // DIMJUST
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextHorizontalPlacement, (DimensionStyleTextHorizontalPlacement) (short) data.Value));
                                    break;
                                case 281: // DIMSD1
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLine1Off, (short) data.Value != 0));
                                    break;
                                case 282: // DIMSD2
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLine2Off, (short) data.Value != 0));
                                    break;
                                case 283: // DIMTOLJ
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesVerticalPlacement, (DimensionStyleTolerancesVerticalPlacement) (short) data.Value));
                                    break;
                                case 284: // DIMTZIN
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimtzin = (short) data.Value;
                                    break;
                                case 285: // DIMALTZ
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimaltz = (short) data.Value;
                                    break;
                                case 286: // DIMALTTZ
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    dimalttz = (short) data.Value;
                                    break;
                                case 288: // DIMUPT
                                    if (data.Code != XDataCode.Int16) return overrides;
                                    short userPositioned = (short) data.Value;
                                    if (userPositioned != 0 && userPositioned != 1) throw new FormatException("DIMUPT must be zero or one.");
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.UserPositionedText, userPositioned != 0));
                                    break;
                                case 289: // AIMATFIT
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.FitOptions, (DimensionStyleFitOptions) (short) data.Value));
                                    break;
                                case 290: // DIMFXLON
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineFixed, (short) data.Value != 0));
                                    break;
                                case 294: // DIMTXTDIRECTION
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextDirection, (DimensionStyleTextDirection) (short) data.Value));
                                    break;
                                case 340: // DIMTXSTY
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    TextStyle dimtxtsty = this.doc.GetObjectByHandle((string) data.Value) as TextStyle;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextStyle, dimtxtsty == null ? this.GetTextStyle(TextStyle.DefaultName) : dimtxtsty));
                                    break;
                                case 341: // DIMLDRBLK
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    BlockRecord dimldrblk = this.doc.GetObjectByHandle((string) data.Value) as BlockRecord;
                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.LeaderArrow, dimldrblk == null ? null : this.doc.Blocks[dimldrblk.Name]));
                                    break;
                                case 342: // DIMBLK used if DIMSAH is false
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    handleDimblk = (string) data.Value;
                                    break;
                                case 343: // DIMBLK1
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    handleDimblk1 = (string) data.Value;
                                    break;
                                case 344: // DIMBLK2
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    handleDimblk2 = (string) data.Value;
                                    break;
                                case 345: // DIMLTYPE
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    Linetype dimltype = this.doc.GetObjectByHandle((string) data.Value) as Linetype ?? this.GetLinetype(Linetype.DefaultName);

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLineLinetype, dimltype));
                                    break;
                                case 346: // DIMLTEX1
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    Linetype dimltex1 = this.doc.GetObjectByHandle((string) data.Value) as Linetype ?? this.GetLinetype(Linetype.DefaultName);

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLine1Linetype, dimltex1));
                                    break;
                                case 347: // DIMLTEX2
                                    if (data.Code != XDataCode.DatabaseHandle)
                                    {
                                        return overrides; // premature end
                                    }

                                    Linetype dimltex2 = this.doc.GetObjectByHandle((string) data.Value) as Linetype ?? this.GetLinetype(Linetype.DefaultName);

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLine2Linetype, dimltex2));
                                    break;
                                case 371: // DIMLWD
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimLineLineweight, (Lineweight) (short) data.Value));
                                    break;
                                case 372: // DIMLWE
                                    if (data.Code != XDataCode.Int16)
                                    {
                                        return overrides; // premature end
                                    }

                                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.ExtLineLineweight, (Lineweight) (short) data.Value));
                                    break;
                            }

                            if (records.MoveNext())
                            {
                                data = records.Current;
                            }
                            else
                            {
                                return overrides; // premature end
                            }
                        }
                    }
                }
            }

            // dimension text fill color
            if (dimtfill >= 0)
            {
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TextFillColor, dimtfill == 2 ? dimtfillclrt : null));
            }

            // dim arrows
            if (dimsah)
            {
                if (!string.IsNullOrEmpty(handleDimblk1))
                {
                    if (long.TryParse(handleDimblk1, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out long nullArrow1) && nullArrow1 == 0)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow1, null));
                    }
                    else if (this.doc.GetObjectByHandle(handleDimblk1) is BlockRecord dimblk1)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow1, this.doc.Blocks[dimblk1.Name]));
                    }
                }
                if (!string.IsNullOrEmpty(handleDimblk2))
                {
                    if (long.TryParse(handleDimblk2, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out long nullArrow2) && nullArrow2 == 0)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow2, null));
                    }
                    else if (this.doc.GetObjectByHandle(handleDimblk2) is BlockRecord dimblk2)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow2, this.doc.Blocks[dimblk2.Name]));
                    }
                }
            }
            else
            {
                // just in case, but it seems that for dimension style overrides the variable DIMSAH seems to be always true,
                // therefore the DIMBLK1 and DIMBLK2 variables will be used 
                if (!string.IsNullOrEmpty(handleDimblk))
                {
                    if (long.TryParse(handleDimblk, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out long nullArrow) && nullArrow == 0)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow1, null));
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow2, null));
                    }
                    else if (this.doc.GetObjectByHandle(handleDimblk) is BlockRecord dimblk)
                    {
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow1, this.doc.Blocks[dimblk.Name]));
                        overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.DimArrow2, this.doc.Blocks[dimblk.Name]));
                    }
                }
            }

            // suppress linear zeros
            if (dimzin >= 0)
            {
                suppress = GetLinearZeroesSuppression(dimzin);
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressLinearLeadingZeros, suppress[0]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressLinearTrailingZeros, suppress[1]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressZeroFeet, suppress[2]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressZeroInches, suppress[3]));
            }

            // suppress angular leading and/or trailing zeros
            switch (dimazin)
            {
                case 0:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularLeadingZeros, false));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularTrailingZeros, false));
                    break;
                case 1:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularLeadingZeros, true));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularTrailingZeros, false));
                    break;
                case 2:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularLeadingZeros, false));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularTrailingZeros, true));
                    break;
                case 3:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularLeadingZeros, true));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.SuppressAngularTrailingZeros, true));
                    break;
            }

            // alternate units format
            switch (dimaltu)
            {
                case 1:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Scientific));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
                case 2:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Decimal));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
                case 3:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Engineering));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
                case 4:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Architectural));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, true));
                    break;
                case 5:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Fractional));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, true));
                    break;
                case 6:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Architectural));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
                case 7:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.Fractional));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
                case 8:
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsLengthUnits, LinearUnitType.WindowsDesktop));
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsStackedUnits, false));
                    break;
            }

            // suppress leading and/or trailing zeros
            if (dimaltz >= 0)
            {
                suppress = GetLinearZeroesSuppression(dimaltz);
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsSuppressLinearLeadingZeros, suppress[0]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsSuppressLinearTrailingZeros, suppress[1]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsSuppressZeroFeet, suppress[2]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.AltUnitsSuppressZeroInches, suppress[3]));
            }

            // suppress leading and/or trailing zeros
            if (dimtzin >= 0)
            {
                suppress = GetLinearZeroesSuppression(dimtzin);
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesSuppressLinearLeadingZeros, suppress[0]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesSuppressLinearTrailingZeros, suppress[1]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesSuppressZeroFeet, suppress[2]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesSuppressZeroInches, suppress[3]));
            }

            // suppress leading and/or trailing zeros
            if (dimalttz >= 0)
            {
                suppress = GetLinearZeroesSuppression(dimalttz);
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesAltSuppressLinearLeadingZeros, suppress[0]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesAltSuppressLinearTrailingZeros, suppress[1]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesAltSuppressZeroFeet, suppress[2]));
                overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesAltSuppressZeroInches, suppress[3]));
            }

            if (dimtol >= 0 || dimlim >= 0 || hasToleranceValue)
            {
                short effectiveTol = dimtol >= 0 ? dimtol : DimensionToleranceSettings.ToleranceFlag(baseStyle.Tolerances);
                short effectiveLim = dimlim >= 0 ? dimlim :
                    baseStyle.Tolerances.DisplayMethod == DimensionStyleTolerancesDisplayMethod.Limits ? (short) 1 : (short) 0;
                var method = DimensionToleranceSettings.Decode(effectiveTol, effectiveLim, dimtp, dimtm);
                // Missing numeric fields remain inherited. A numeric-only packet needs
                // a derived method only when it changes the inherited presentation.
                if (dimtol >= 0 || dimlim >= 0 || method != baseStyle.Tolerances.DisplayMethod)
                    overrides.Add(new DimensionStyleOverride(DimensionStyleOverrideType.TolerancesDisplayMethod, method));
            }

            return overrides;
        }

        private AlignedDimension ReadAlignedDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 firstRef = Vector3.Zero;
            Vector3 secondRef = Vector3.Zero;
            double obliqueAngle = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.AlignedDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        firstRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        firstRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        firstRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        secondRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        secondRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        secondRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 52:
                        obliqueAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new List<Vector3>
                {
                    firstRef, secondRef, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            AlignedDimension entity = new AlignedDimension
            {
                FirstReferencePoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                SecondReferencePoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                ObliqueAngle = obliqueAngle,
                Elevation = ocsPoints[2].Z,
                Normal = normal
            };

            entity.SetDimensionLinePosition(new Vector2(ocsPoints[2].X, ocsPoints[2].Y));

            entity.XData.AddRange(xData);

            return entity;
        }

        private LinearDimension ReadLinearDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 firstRef = Vector3.Zero;
            Vector3 secondRef = Vector3.Zero;
            double rot = 0.0;
            double obliqueAngle = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.AlignedDimension || marker == SubclassMarker.LinearDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        firstRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        firstRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        firstRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        secondRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        secondRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        secondRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rot = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 52:
                        obliqueAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new List<Vector3>
                {
                    firstRef, secondRef, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            LinearDimension entity = new LinearDimension
            {
                FirstReferencePoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                SecondReferencePoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                Rotation = rot,
                ObliqueAngle = obliqueAngle,
                Elevation = ocsPoints[2].Z,
                Normal = normal
            };

            entity.SetDimensionLinePosition(new Vector2(ocsPoints[2].X, ocsPoints[2].Y));

            entity.XData.AddRange(xData);

            return entity;
        }

        private RadialDimension ReadRadialDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 circunferenceRef = Vector3.Zero;
            double leaderLength = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.RadialDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 15:
                        circunferenceRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        circunferenceRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        circunferenceRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        leaderLength = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new List<Vector3>
                {
                    circunferenceRef, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            RadialDimension entity = new RadialDimension
            {
                ReferencePoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                CenterPoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                DefinitionPoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                LeaderLength = leaderLength,
                Elevation = ocsPoints[1].Z,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private DiametricDimension ReadDiametricDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 circunferenceRef = Vector3.Zero;
            double leaderLength = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.DiametricDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 15:
                        circunferenceRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        circunferenceRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        circunferenceRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        leaderLength = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new List<Vector3>
                {
                    circunferenceRef, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            Vector3 center = Vector3.MidPoint(ocsPoints[0], ocsPoints[1]);
            DiametricDimension entity = new DiametricDimension
            {
                CenterPoint = new Vector2(center.X, center.Y),
                ReferencePoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                DefinitionPoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                LeaderLength = leaderLength,
                Elevation = ocsPoints[1].Z,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Angular3PointDimension ReadAngular3PointDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 center = Vector3.Zero;
            Vector3 firstRef = Vector3.Zero;
            Vector3 secondRef = Vector3.Zero;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Angular3PointDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        firstRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        firstRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        firstRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        secondRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        secondRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        secondRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 15:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new[]
                {
                    center, firstRef, secondRef, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            Angular3PointDimension entity = new Angular3PointDimension
            {
                CenterPoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                StartPoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                EndPoint = new Vector2(ocsPoints[2].X, ocsPoints[2].Y),
                Elevation = ocsPoints[3].Z
            };

            entity.SetDimensionLinePosition(new Vector2(ocsPoints[3].X, ocsPoints[3].Y));

            entity.XData.AddRange(xData);

            return entity;
        }

        private Angular2LineDimension ReadAngular2LineDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 startFirstLine = Vector3.Zero;
            Vector3 endFirstLine = Vector3.Zero;
            Vector3 startSecondLine = Vector3.Zero;
            Vector3 arcDefinitionPoint = Vector3.Zero;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Angular2LineDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        startFirstLine.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        startFirstLine.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        startFirstLine.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        endFirstLine.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        endFirstLine.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        endFirstLine.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 15:
                        startSecondLine.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        startSecondLine.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        startSecondLine.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 16:
                        arcDefinitionPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 26:
                        arcDefinitionPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 36:
                        arcDefinitionPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new[]
                {
                    startFirstLine, endFirstLine, startSecondLine, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            Vector2 startL0 = new Vector2(ocsPoints[0].X, ocsPoints[0].Y);
            Vector2 endL0 = new Vector2(ocsPoints[1].X, ocsPoints[1].Y);
            Vector2 startL1 = new Vector2(ocsPoints[2].X, ocsPoints[2].Y);
            Vector2 endL1 = new Vector2(ocsPoints[3].X, ocsPoints[3].Y);

            Vector2 dir1 = Vector2.Normalize(endL0 - startL0);
            Vector2 dir2 = Vector2.Normalize(endL1 - startL1);
            if (Vector2.AreParallel(dir1, dir2)) return null;
               
            Angular2LineDimension entity = new Angular2LineDimension
            {
                StartFirstLine = startL0,
                EndFirstLine = endL0,
                StartSecondLine = startL1,
                EndSecondLine = endL1,
                Elevation = ocsPoints[3].Z
            };

            entity.SetDimensionLinePosition(new Vector2(arcDefinitionPoint.X, arcDefinitionPoint.Y));

            entity.XData.AddRange(xData);

            return entity;
        }

        private OrdinateDimension ReadOrdinateDimension(Vector3 defPoint, OrdinateDimensionAxis axis, ref Vector3 normal, double rotation)
        {
            Vector3 firstPoint = Vector3.Zero;
            Vector3 secondPoint = Vector3.Zero;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.OrdinateDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        firstPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        firstPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        firstPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        secondPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        secondPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        secondPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new[]
                {
                    firstPoint, secondPoint, defPoint
                },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            OrdinateDimension entity = new OrdinateDimension
            {
                Origin = new Vector2(ocsPoints[2].X, ocsPoints[2].Y),
                Rotation = rotation,
                Axis = axis,
                FeaturePoint = new Vector2(ocsPoints[0].X, ocsPoints[0].Y),
                LeaderEndPoint = new Vector2(ocsPoints[1].X, ocsPoints[1].Y),
                DefinitionPoint = new Vector2(ocsPoints[2].X, ocsPoints[2].Y),
                Elevation = ocsPoints[2].Z,
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private ArcLengthDimension ReadArcLengthDimension(Vector3 defPoint, ref Vector3 normal)
        {
            Vector3 center = Vector3.Zero;
            Vector3 firstRef = Vector3.Zero;
            Vector3 secondRef = Vector3.Zero;
            Vector3 leaderPoint1 = Vector3.Zero;
            Vector3 leaderPoint2 = Vector3.Zero;
            bool hasLeaderPoint1 = false;
            bool hasLeaderPoint2 = false;
            bool isPartial = false;
            double arcStartParameter = 0.0;
            double arcEndParameter = 0.0;
            bool hasLeader = false;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.ArcDimension;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 13:
                        firstRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        firstRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        firstRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        secondRef.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        secondRef.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        secondRef.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 15:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 16:
                        leaderPoint1.X = this.chunk.ReadDouble();
                        hasLeaderPoint1 = true;
                        this.chunk.Next();
                        break;
                    case 26:
                        leaderPoint1.Y = this.chunk.ReadDouble();
                        hasLeaderPoint1 = true;
                        this.chunk.Next();
                        break;
                    case 36:
                        leaderPoint1.Z = this.chunk.ReadDouble();
                        hasLeaderPoint1 = true;
                        this.chunk.Next();
                        break;
                    case 17:
                        leaderPoint2.X = this.chunk.ReadDouble();
                        hasLeaderPoint2 = true;
                        this.chunk.Next();
                        break;
                    case 27:
                        leaderPoint2.Y = this.chunk.ReadDouble();
                        hasLeaderPoint2 = true;
                        this.chunk.Next();
                        break;
                    case 37:
                        leaderPoint2.Z = this.chunk.ReadDouble();
                        hasLeaderPoint2 = true;
                        this.chunk.Next();
                        break;
                    case 70:
                        isPartial = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 41:
                        arcStartParameter = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 42:
                        arcEndParameter = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 71:
                        hasLeader = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<Vector3> ocsPoints = MathHelper.Transform(
                new[] { center, firstRef, secondRef, defPoint },
                normal, CoordinateSystem.World, CoordinateSystem.Object);

            Vector2 arcCenter = new Vector2(ocsPoints[0].X, ocsPoints[0].Y);
            Vector2 arcStart = new Vector2(ocsPoints[1].X, ocsPoints[1].Y);
            Vector2 arcEnd = new Vector2(ocsPoints[2].X, ocsPoints[2].Y);

            double radius = Vector2.Distance(arcCenter, arcStart);
            if (radius <= 0.0 || double.IsNaN(radius) || double.IsInfinity(radius))
            {
                return null;
            }

            ArcLengthDimension entity = new ArcLengthDimension
            {
                CenterPoint = arcCenter,
                Radius = radius,
                StartAngle = Vector2.Angle(arcStart - arcCenter) * MathHelper.RadToDeg,
                EndAngle = Vector2.Angle(arcEnd - arcCenter) * MathHelper.RadToDeg,
                Elevation = ocsPoints[3].Z,
                IsPartial = isPartial,
                ArcStartParameter = arcStartParameter,
                ArcEndParameter = arcEndParameter,
                HasLeader = hasLeader,
                LeaderPoint1 = hasLeaderPoint1 ? (Vector3?) leaderPoint1 : null,
                LeaderPoint2 = hasLeaderPoint2 ? (Vector3?) leaderPoint2 : null
            };

            entity.SetDimensionLinePosition(new Vector2(ocsPoints[3].X, ocsPoints[3].Y));

            entity.XData.AddRange(xData);

            return entity;
        }

        private Ellipse ReadEllipse()
        {
            Vector3 center = Vector3.Zero;
            Vector3 axisPoint = Vector3.Zero;
            Vector3 normal = Vector3.UnitZ;
            double[] param = new double[2];
            double ratio = 0.0;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Ellipse;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        center.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        center.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        center.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        axisPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        axisPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        axisPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        ratio = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        param[0] = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 42:
                        param[1] = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            DxfEllipseParameterCodec.ReadAxes(axisPoint, normal, ratio,
                out double majorAxis, out double minorAxis, out double rotation);

            Ellipse ellipse = new Ellipse(center, majorAxis, minorAxis)
            {
                Rotation = rotation,
                Normal = normal
            };

            ellipse.XData.AddRange(xData);

            SetEllipseParameters(ellipse, param);

            return ellipse;
        }

        private static void SetEllipseParameters(Ellipse ellipse, double[] param)
        {
            DxfEllipseParameterCodec.Decode(ellipse, param[0], param[1]);
        }

        private Point ReadPoint()
        {
            Vector3 location = Vector3.Zero;
            Vector3 normal = Vector3.UnitZ;
            double thickness = 0.0;
            double rotation = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Point;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        location.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        location.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        location.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = 360.0 - this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            Point entity = new Point
            {
                Position = location,
                Thickness = thickness,
                Rotation = rotation,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Face3D ReadFace3d()
        {
            Vector3 v0 = Vector3.Zero;
            Vector3 v1 = Vector3.Zero;
            Vector3 v2 = Vector3.Zero;
            Vector3 v3 = Vector3.Zero;
            bool hasV3 = false;
            Face3DEdgeFlags flags = Face3DEdgeFlags.None;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Face3D;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        v0.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        v0.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        v0.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        v1.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        v1.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        v1.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        v2.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        v2.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        v2.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        v3.X = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 23:
                        v3.Y = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 33:
                        v3.Z = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (Face3DEdgeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!hasV3)
            {
                v3 = v2;
            }

            Face3D entity = new Face3D
            {
                FirstVertex = v0,
                SecondVertex = v1,
                ThirdVertex = v2,
                FourthVertex = v3,
                EdgeFlags = flags
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Shape ReadShape()
        {
            string name = string.Empty;
            Vector3 position = Vector3.Zero;
            double size = 1.0;
            double rotation = 0.0;
            double obliqueAngle = 0.0;
            double widthFactor = 1.0;
            double thickness = 0.0;
            double rotateNegativeSize = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Shape;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        size = this.chunk.ReadDouble();
                        if (MathHelper.IsZero(size))
                        {
                            size = 1.0;
                        }
                        else if (size < 0.0)
                        {
                            size = Math.Abs(size);
                            rotateNegativeSize = 180;
                        }
                        this.chunk.Next();
                        break;
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        widthFactor = this.chunk.ReadDouble();
                        if (MathHelper.IsZero(widthFactor))
                        {
                            widthFactor = 1.0;
                        }
                        this.chunk.Next();
                        break;
                    case 51:
                        obliqueAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            // if the shape has no name it will be skipped
            if (string.IsNullOrEmpty(name))
            {
                return null;
            }

            // the shape definition does not store any information about the ShapeStyle where the geometry of the shape is stored
            // we will look for a shape with the specified name inside any of the shape styles defined in the document.
            // if none are found the shape will be skipped.
            ShapeStyle style = this.doc.ShapeStyles.ContainsShapeName(name);
            // if a shape style has not been found that contains a shape definition with the specified name, the shape will be skipped
            if (style == null)
            {
                return null;
            }
            
            Shape entity = new Shape(name, style)
            {
                // The official DXF documentation is WRONG the SHAPE position is saved as OCS coordinates NOT as WCS
                Position = MathHelper.Transform(position, normal, CoordinateSystem.Object, CoordinateSystem.World),
                Size = size,
                Rotation = rotation + rotateNegativeSize,
                WidthFactor = widthFactor,
                ObliqueAngle = obliqueAngle,
                Thickness = thickness,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Solid ReadSolid()
        {
            Vector3 v0 = Vector3.Zero;
            Vector3 v1 = Vector3.Zero;
            Vector3 v2 = Vector3.Zero;
            Vector3 v3 = Vector3.Zero;
            bool hasV3 = false;
            double thickness = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Solid;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        v0.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        v0.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        v0.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        v1.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        v1.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        v1.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        v2.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        v2.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        v2.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        v3.X = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 23:
                        v3.Y = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 33:
                        v3.Z = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!hasV3)
            {
                v3 = v2;
            }

            Solid entity = new Solid
            {
                FirstVertex = new Vector2(v0.X, v0.Y),
                SecondVertex = new Vector2(v1.X, v1.Y),
                ThirdVertex = new Vector2(v2.X, v2.Y),
                FourthVertex = new Vector2(v3.X, v3.Y),
                Elevation = v0.Z,
                Thickness = thickness,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Trace ReadTrace()
        {
            Vector3 v0 = Vector3.Zero;
            Vector3 v1 = Vector3.Zero;
            Vector3 v2 = Vector3.Zero;
            Vector3 v3 = Vector3.Zero;
            bool hasV3 = false;
            double thickness = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Trace;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        v0.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        v0.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        v0.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        v1.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        v1.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        v1.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        v2.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        v2.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        v2.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        v3.X = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 23:
                        v3.Y = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 33:
                        v3.Z = this.chunk.ReadDouble();
                        hasV3 = true;
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!hasV3)
            {
                v3 = v2;
            }

            Trace entity = new Trace
            {
                FirstVertex = new Vector2(v0.X, v0.Y),
                SecondVertex = new Vector2(v1.X, v1.Y),
                ThirdVertex = new Vector2(v2.X, v2.Y),
                FourthVertex = new Vector2(v3.X, v3.Y),
                Elevation = v0.Z,
                Thickness = thickness,
                Normal = normal
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Spline ReadSpline(bool stopAtHelix = false)
        {
            SplineTypeFlags flags = SplineTypeFlags.Open;
            Vector3 normal = Vector3.UnitZ;
            bool hasNormal = false;
            short degree = 3;

            List<double> knots = new List<double>();
            List<Vector3> ctrlPoints = new List<Vector3>();
            List<double> rawWeights = new List<double>();
            Dictionary<int, double> perControlWeights = new Dictionary<int, double>();
            double ctrlX = 0;
            double ctrlY = 0;
            double ctrlZ = 0;
            bool hasCtrlX = false;
            bool hasCtrlY = false;
            bool hasCtrlZ = false;

            // tolerances (not used)
            double knotTolerance = 0.0000001;
            double ctrlPointTolerance = 0.0000001;
            double fitTolerance = 0.0000000001;

            // start and end tangents
            double stX = 0;
            double stY = 0;
            double stZ = 0;
            bool hasStartTangent = false;
            double etX = 0;
            double etY = 0;
            double etZ = 0;
            bool hasEndTangent = false;

            // fit points variable
            List<Vector3> fitPoints = new List<Vector3>();
            double fitX = 0;
            double fitY = 0;
            double fitZ = 0;
            bool hasFitX = false;
            bool hasFitY = false;
            bool hasFitZ = false;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0 && !(stopAtHelix && this.chunk.Code == 100 && this.chunk.ReadString() == SubclassMarker.Helix))
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Spline;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        hasNormal = true;
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        hasNormal = true;
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        hasNormal = true;
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (SplineTypeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        degree = this.chunk.ReadShort();
                        if (degree < 1)
                        {
                            degree = 1;
                        }
                        else if (degree > Spline.MaxDegree)
                        {
                            degree = Spline.MaxDegree;
                        }
                        this.chunk.Next();
                        break;
                    case 72:
                        // the spline entity can actually hold a larger number of knots, we cannot use this information it might be wrong.
                        //short numKnots = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        // the spline entity can actually hold a larger number of control points
                        //short numCtrlPoints = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 74:
                        // the spline entity can actually hold a larger number of fit points, we cannot use this information it might be wrong.
                        //numFitPoints = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 42:
                        knotTolerance = this.chunk.ReadDouble();
                        if (knotTolerance <= 0) knotTolerance = 0.0000001;
                        this.chunk.Next();
                        break;
                    case 43:
                        ctrlPointTolerance = this.chunk.ReadDouble();
                        if (ctrlPointTolerance <= 0) ctrlPointTolerance = 0.0000001;
                        this.chunk.Next();
                        break;
                    case 44:
                        fitTolerance = this.chunk.ReadDouble();
                        if (fitTolerance <= 0) fitTolerance = 0.0000000001;
                        this.chunk.Next();
                        break;
                    case 12:
                        stX = this.chunk.ReadDouble();
                        hasStartTangent = true;
                        this.chunk.Next();
                        break;
                    case 22:
                        stY = this.chunk.ReadDouble();
                        hasStartTangent = true;
                        this.chunk.Next();
                        break;
                    case 32:
                        stZ = this.chunk.ReadDouble();
                        hasStartTangent = true;
                        this.chunk.Next();
                        break;
                    case 13:
                        etX = this.chunk.ReadDouble();
                        hasEndTangent = true;
                        this.chunk.Next();
                        break;
                    case 23:
                        etY = this.chunk.ReadDouble();
                        hasEndTangent = true;
                        this.chunk.Next();
                        break;
                    case 33:
                        etZ = this.chunk.ReadDouble();
                        hasEndTangent = true;
                        this.chunk.Next();
                        break;
                    case 40:
                        // multiple code 40 entries, one per knot value
                        knots.Add(this.chunk.ReadDouble());
                        this.chunk.Next();
                        break;
                    case 10:
                        if (hasCtrlX)
                        {
                            ctrlPoints.Add(new Vector3(ctrlX, ctrlY, ctrlZ));
                            ctrlX = 0; ctrlY = 0; ctrlZ = 0;
                            hasCtrlX = false; hasCtrlY = false; hasCtrlZ = false;
                        }
                        ctrlX = this.chunk.ReadDouble();
                        hasCtrlX = true;
                        this.chunk.Next();
                        break;
                    case 20:
                        if (hasCtrlY)
                        {
                            ctrlPoints.Add(new Vector3(ctrlX, ctrlY, ctrlZ));
                            ctrlX = 0; ctrlY = 0; ctrlZ = 0;
                            hasCtrlX = false; hasCtrlY = false; hasCtrlZ = false;
                        }
                        ctrlY = this.chunk.ReadDouble();
                        hasCtrlY = true;
                        this.chunk.Next();
                        break;
                    case 30:
                        if (hasCtrlZ)
                        {
                            ctrlPoints.Add(new Vector3(ctrlX, ctrlY, ctrlZ));
                            ctrlX = 0; ctrlY = 0; ctrlZ = 0;
                            hasCtrlX = false; hasCtrlY = false; hasCtrlZ = false;
                        }
                        ctrlZ = this.chunk.ReadDouble();
                        hasCtrlZ = true;
                        this.chunk.Next();
                        break;
                    case 41:
                        // code 41 might appear before or after the control point coordinates, or only for non-unit weights
                        double weight = this.chunk.ReadDouble();
                        rawWeights.Add(weight);
                        if (hasCtrlX || hasCtrlY || hasCtrlZ)
                        {
                            perControlWeights[ctrlPoints.Count] = weight;
                        }
                        this.chunk.Next();
                        break;
                    case 11:
                        if (hasFitX)
                        {
                            fitPoints.Add(new Vector3(fitX, fitY, fitZ));
                            fitX = 0; fitY = 0; fitZ = 0;
                            hasFitX = false; hasFitY = false; hasFitZ = false;
                        }
                        fitX = this.chunk.ReadDouble();
                        hasFitX = true;
                        this.chunk.Next();
                        break;
                    case 21:
                        if (hasFitY)
                        {
                            fitPoints.Add(new Vector3(fitX, fitY, fitZ));
                            fitX = 0; fitY = 0; fitZ = 0;
                            hasFitX = false; hasFitY = false; hasFitZ = false;
                        }
                        fitY = this.chunk.ReadDouble();
                        hasFitY = true;
                        this.chunk.Next();
                        break;
                    case 31:
                        if (hasFitZ)
                        {
                            fitPoints.Add(new Vector3(fitX, fitY, fitZ));
                            fitX = 0; fitY = 0; fitZ = 0;
                            hasFitX = false; hasFitY = false; hasFitZ = false;
                        }
                        fitZ = this.chunk.ReadDouble();
                        hasFitZ = true;
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (hasCtrlX || hasCtrlY || hasCtrlZ)
            {
                ctrlPoints.Add(new Vector3(ctrlX, ctrlY, ctrlZ));
            }
            if (hasFitX || hasFitY || hasFitZ)
            {
                fitPoints.Add(new Vector3(fitX, fitY, fitZ));
            }
            Vector3? startTangent = hasStartTangent ? (Vector3?) new Vector3(stX, stY, stZ) : null;
            Vector3? endTangent = hasEndTangent ? (Vector3?) new Vector3(etX, etY, etZ) : null;

            if (stopAtHelix && this.chunk.Code == 0)
                throw new InvalidDataException("HELIX is missing its AcDbHelix subclass.");

            if (ctrlPoints.Count == 0 && fitPoints.Count == 0)
            {
                return null;
            }

            List<double> weights;
            if (rawWeights.Count == 0)
            {
                weights = null;
            }
            else if (rawWeights.Count == ctrlPoints.Count)
            {
                weights = rawWeights;
            }
            else if (ctrlPoints.Count > 0)
            {
                weights = new List<double>(ctrlPoints.Count);
                for (int i = 0; i < ctrlPoints.Count; i++)
                {
                    weights.Add(1.0);
                }
                if (perControlWeights.Count == rawWeights.Count)
                {
                    foreach (KeyValuePair<int, double> pair in perControlWeights)
                    {
                        if (pair.Key >= 0 && pair.Key < weights.Count)
                        {
                            weights[pair.Key] = pair.Value;
                        }
                    }
                }
                else
                {
                    int limit = Math.Min(rawWeights.Count, weights.Count);
                    for (int i = 0; i < limit; i++)
                    {
                        weights[i] = rawWeights[i];
                    }
                }
            }
            else
            {
                weights = null;
            }

            SplineCreationMethod method;
            if (fitPoints.Count == 0)
            {
                method = SplineCreationMethod.ControlPoints;
            }
            else if (ctrlPoints.Count == 0)
            {
                method = SplineCreationMethod.FitPoints;
            }
            else
            {
                method = flags.HasFlag(SplineTypeFlags.FitPointCreationMethod) ? SplineCreationMethod.FitPoints : SplineCreationMethod.ControlPoints;
            }

            // Bit 2 is the documented periodic flag. The higher marker is an
            // existing compatibility convention, not a prerequisite for it.
            bool isPeriodic = flags.HasFlag(SplineTypeFlags.Periodic) ||
                              flags.HasFlag(SplineTypeFlags.ClosedPeriodicSpline);

            IEnumerable<Vector3> ctorControls;
            IEnumerable<double> ctorWeights;
            IEnumerable<double> ctorKnots;

            if (ctrlPoints.Count < 2)
            {
                if (fitPoints.Count == 0)
                {
                    return null;
                }
                method = SplineCreationMethod.FitPoints;
                ctorControls = null;
                ctorWeights = null;
                ctorKnots = null;
            }
            else
            {
                if (ctrlPoints.Count < degree + 1)
                {
                    degree = (short) Math.Max(1, ctrlPoints.Count - 1);
                }

                if (isPeriodic && CanCompactPeriodicSpline(ctrlPoints, weights, knots, degree))
                {
                    // Preserve the established compact representation only when it is
                    // exactly equivalent to the complete serialized rational basis.
                    ctrlPoints.RemoveRange(0, degree);
                    weights?.RemoveRange(0, degree);
                }

                long expectedExplicitKnots = (long) ctrlPoints.Count + degree + 1;
                long expectedCompactPeriodicKnots = (long) ctrlPoints.Count + 2L * degree + 1;
                bool validKnots = isPeriodic
                    ? (knots.Count == expectedExplicitKnots || knots.Count == expectedCompactPeriodicKnots)
                    : (knots.Count == expectedExplicitKnots);
                if (!validKnots)
                {
                    knots = new List<double>(Spline.CreateKnotVector(ctrlPoints.Count, degree, isPeriodic));
                }

                ctorControls = ctrlPoints;
                ctorWeights = weights;
                ctorKnots = knots;
            }

            Spline entity = new Spline(ctorControls, ctorWeights, ctorKnots, degree, fitPoints, method, isPeriodic)
            {
                KnotTolerance = knotTolerance,
                CtrlPointTolerance = ctrlPointTolerance,
                FitTolerance = fitTolerance,
                StartTangent = startTangent,
                EndTangent = endTangent
            };

            if (flags.HasFlag(SplineTypeFlags.FitChord))
            {
                entity.KnotParameterization = SplineKnotParameterization.FitChord;
            }
            else if (flags.HasFlag(SplineTypeFlags.FitSqrtChord))
            {
                entity.KnotParameterization = SplineKnotParameterization.FitSqrtChord;
            }
            else if (flags.HasFlag(SplineTypeFlags.FitUniform))
            {
                entity.KnotParameterization = SplineKnotParameterization.FitUniform;
            }
            else if (flags.HasFlag(SplineTypeFlags.FitCustom))
            {
                entity.KnotParameterization = SplineKnotParameterization.FitCustom;
            }

            if ((stopAtHelix || hasNormal) && !Vector3.Equals(Vector3.Zero, normal, 0.0))
            {
                entity.Normal = normal;
            }
            if (!stopAtHelix && (hasNormal || flags.HasFlag(SplineTypeFlags.Planar)))
            {
                entity.HasPlanarNormal = true;
            }
            entity.XData.AddRange(xData);

            return entity;
        }

        private Insert ReadInsert(bool isBlockEntity)
        {
            Vector3 basePoint = Vector3.Zero;
            Vector3 normal = Vector3.UnitZ;
            Vector3 scale = new Vector3(1.0, 1.0, 1.0);
            double rotation = 0.0;
            short columns = 1, rows = 1;
            bool attributesFollow = false;
            double columnSpacing = 0.0, rowSpacing = 0.0;
            string blockName = null;
            Block block = null;
            List<Attribute> attributes = new List<Attribute>();
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    publicSubclass = marker == SubclassMarker.Insert || marker == SubclassMarker.MInsert;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 2:
                        blockName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (!isBlockEntity)
                        {
                            block = this.GetBlock(blockName);
                        }
                        this.chunk.Next();
                        break;
                    case 10:
                        basePoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        basePoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        basePoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        scale.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 42:
                        scale.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 43:
                        scale.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 66:
                        attributesFollow = this.chunk.ReadShort() == 1;
                        this.chunk.Next();
                        break;
                    case 70:
                    case 71:
                        short count = this.chunk.ReadShort();
                        if (count < 1)
                        {
                            throw new InvalidDataException(string.Format("INSERT array count for group {0} must be positive at position {1}.", this.chunk.Code, this.chunk.CurrentPosition));
                        }
                        if (this.chunk.Code == 70) columns = count;
                        else rows = count;
                        this.chunk.Next();
                        break;
                    case 44:
                        columnSpacing = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 45:
                        rowSpacing = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            bool foundAttribute = false;
            while (this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.Attribute)
            {
                foundAttribute = true;
                Attribute attribute = this.ReadAttribute(block, isBlockEntity);
                if (attribute != null) attributes.Add(attribute);
            }
            EndSequence sequenceEnd = null;
            if (this.chunk.Code == 0 && this.chunk.ReadString() == DxfObjectCode.EndSequence)
                sequenceEnd = this.ReadInsertSequenceEnd();
            else if (attributesFollow || foundAttribute)
                throw new FormatException("An INSERT attribute sequence requires SEQEND.");

            if (!isBlockEntity && block == null)
            {
                return null;
            }
            if (isBlockEntity && (string.IsNullOrEmpty(blockName) || (!blockName.StartsWith("*", StringComparison.Ordinal) && !TableObject.IsValidName(blockName))))
            {
                return null;
            }

            // It is a lot more intuitive to give the position in world coordinates and then define the orientation with the normal.
            Vector3 wcsBasePoint = MathHelper.Transform(basePoint, normal, CoordinateSystem.Object, CoordinateSystem.World);
            Insert insert = new Insert(attributes)
            {
                Block = block,
                Position = wcsBasePoint,
                Rotation = rotation,
                ColumnCount = columns,
                RowCount = rows,
                ColumnSpacing = columnSpacing,
                RowSpacing = rowSpacing,
                Normal = normal
            };
            insert.RestoreSequenceEnd(sequenceEnd);
            insert.RestoreScale(scale);
            insert.XData.AddRange(xData);

            // post process nested inserts
            if (isBlockEntity)
            {
                this.nestedInserts.Add(insert, blockName);
            }

            return insert;
        }

        private Line ReadLine()
        {
            Vector3 start = Vector3.Zero;
            Vector3 end = Vector3.Zero;
            Vector3 normal = Vector3.UnitZ;
            double thickness = 0.0;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Line;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        start.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        start.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        start.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        end.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        end.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        end.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            Line entity = new Line
            {
                StartPoint = start,
                EndPoint = end,
                Normal = normal,
                Thickness = thickness
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private Ray ReadRay()
        {
            Vector3 origin = Vector3.Zero;
            Vector3 direction = Vector3.UnitX;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Ray;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        origin.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        origin.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        origin.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        direction.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        direction.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        direction.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (Vector3.Equals(Vector3.Zero, direction, 0.0))
            {
                return null;
            }

            Ray entity = new Ray
            {
                Origin = origin,
                Direction = direction
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private XLine ReadXLine()
        {
            Vector3 origin = Vector3.Zero;
            Vector3 direction = Vector3.UnitX;
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.XLine;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 10:
                        origin.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        origin.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        origin.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        direction.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        direction.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        direction.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (Vector3.Equals(Vector3.Zero, direction, 0.0))
            {
                return null;
            }

            XLine entity = new XLine
            {
                Origin = origin,
                Direction = direction
            };

            entity.XData.AddRange(xData);

            return entity;
        }

        private MLine ReadMLine()
        {
            string styleName = null;
            string styleHandle = null;
            double scale = 1.0;
            MLineJustification justification = MLineJustification.Zero;
            MLineFlags flags = MLineFlags.Has;
            int numVertexes = 0;
            int numStyleElements = 0;
            double elevation = 0.0;
            Vector3 normal = Vector3.UnitZ;
            List<RawMLineVertex> rawSegments = new List<RawMLineVertex>();
            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.MLine;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 2:
                        // the MLineStyle is defined in the objects sections after the definition of the entity, something similar happens with the image entity
                        // the MLineStyle will be applied to the MLine after parsing the whole file
                        styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.CMLStyle;
                        }
                        this.chunk.Next();
                        break;
                    case 340:
                        styleHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 40:
                        scale = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 70:
                        justification = (MLineJustification) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        flags = (MLineFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        numVertexes = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        numStyleElements = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 10:
                        // this info is not needed it is repeated in the vertexes list
                        this.chunk.Next();
                        break;
                    case 20:
                        // this info is not needed it is repeated in the vertexes list
                        this.chunk.Next();
                        break;
                    case 30:
                        // this info is not needed it is repeated in the vertexes list
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        // Defer WCS->OCS transform until all tags (including trailing 210/220/230) are read.
                        rawSegments = this.ReadRawMLineSegments(numVertexes, numStyleElements);
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            List<MLineVertex> segments = new List<MLineVertex>(rawSegments.Count);
            if (rawSegments.Count > 0)
            {
                Matrix3 trans = MathHelper.ArbitraryAxis(normal).Transpose();
                foreach (RawMLineVertex raw in rawSegments)
                {
                    Vector3 vertex = trans * raw.Position;
                    Vector3 dir = trans * raw.Direction;
                    Vector3 miter = trans * raw.Miter;
                    elevation = vertex.Z;
                    segments.Add(new MLineVertex(
                        new Vector2(vertex.X, vertex.Y),
                        new Vector2(dir.X, dir.Y),
                        new Vector2(miter.X, miter.Y),
                        raw.Distances,
                        raw.AreaFillParameters));
                }
            }

            MLine mline = new MLine
            {
                Elevation = elevation,
                Scale = scale,
                Justification = justification,
                Normal = normal,
                Flags = flags
            };
            mline.Vertexes.AddRange(segments);
            mline.XData.AddRange(xData);

            // save the referenced style name (and optional handle fallback) for post processing
            this.mLineToStyleNames.Add(mline, styleName);
            if (!string.IsNullOrEmpty(styleHandle) && styleHandle != "0")
            {
                this.mLineToStyleHandles[mline] = styleHandle;
            }

            return mline;
        }

        private sealed class RawMLineVertex
        {
            public Vector3 Position;
            public Vector3 Direction;
            public Vector3 Miter;
            public List<double>[] Distances;
            public List<double>[] AreaFillParameters;
        }

        private List<RawMLineVertex> ReadRawMLineSegments(int numVertexes, int numStyleElements)
        {
            List<RawMLineVertex> segments = new List<RawMLineVertex>();
            if (numVertexes <= 0 || numStyleElements < 0)
            {
                if (this.chunk.Code == 11) this.chunk.Next();
                return segments;
            }

            for (int i = 0; i < numVertexes && this.chunk.Code == 11; i++)
            {
                Vector3 vertex = new Vector3();
                vertex.X = this.chunk.ReadDouble(); // code 11
                this.chunk.Next();
                if (this.chunk.Code == 21) { vertex.Y = this.chunk.ReadDouble(); this.chunk.Next(); }
                if (this.chunk.Code == 31) { vertex.Z = this.chunk.ReadDouble(); this.chunk.Next(); }

                Vector3 dir = new Vector3();
                if (this.chunk.Code == 12) { dir.X = this.chunk.ReadDouble(); this.chunk.Next(); }
                if (this.chunk.Code == 22) { dir.Y = this.chunk.ReadDouble(); this.chunk.Next(); }
                if (this.chunk.Code == 32) { dir.Z = this.chunk.ReadDouble(); this.chunk.Next(); }

                Vector3 miter = new Vector3();
                if (this.chunk.Code == 13) { miter.X = this.chunk.ReadDouble(); this.chunk.Next(); }
                if (this.chunk.Code == 23) { miter.Y = this.chunk.ReadDouble(); this.chunk.Next(); }
                if (this.chunk.Code == 33) { miter.Z = this.chunk.ReadDouble(); this.chunk.Next(); }

                List<double>[] distances = new List<double>[numStyleElements];
                List<double>[] areaFillParameters = new List<double>[numStyleElements];
                for (int j = 0; j < numStyleElements; j++)
                {
                    distances[j] = new List<double>();
                    areaFillParameters[j] = new List<double>();
                    if (this.chunk.Code == 74)
                    {
                        short numDistances = this.chunk.ReadShort(); // code 74
                        this.chunk.Next();
                        for (short k = 0; k < numDistances && this.chunk.Code == 41; k++)
                        {
                            distances[j].Add(this.chunk.ReadDouble()); // code 41
                            this.chunk.Next();
                        }
                    }

                    if (this.chunk.Code == 75)
                    {
                        short numFillParams = this.chunk.ReadShort(); // code 75
                        this.chunk.Next();
                        for (short k = 0; k < numFillParams && this.chunk.Code == 42; k++)
                        {
                            areaFillParameters[j].Add(this.chunk.ReadDouble()); // code 42
                            this.chunk.Next();
                        }
                    }
                }

                segments.Add(new RawMLineVertex
                {
                    Position = vertex,
                    Direction = dir,
                    Miter = miter,
                    Distances = distances,
                    AreaFillParameters = areaFillParameters
                });
            }

            return segments;
        }

        private Polyline2D ReadPolyline2D(Polyline polyline)
        {
            // Polyline2D, the vertexes are expressed in local coordinates
            List<Polyline2DVertex> polylineVertexes = new List<Polyline2DVertex>();

            if (polyline.Flags.HasFlag(PolylineTypeFlags.SplineFit))
            {
                foreach (Vertex v in polyline.Vertexes)
                {
                    // the vertex list will only store the vertexes of the original polyline
                    if (v.Flags.HasFlag(VertexTypeFlags.SplineFrameControlPoint))
                    {
                        Polyline2DVertex point = new Polyline2DVertex
                        {
                            Position = new Vector2(v.Position.X, v.Position.Y),
                            StartWidth = v.StartWidth,
                            EndWidth = v.EndWidth,
                        };
                        polylineVertexes.Add(point);
                    }
                }
            }
            else
            {
                foreach (Vertex v in polyline.Vertexes)
                {
                    Polyline2DVertex vertex = new Polyline2DVertex
                    {
                        Position = new Vector2(v.Position.X, v.Position.Y),
                        Bulge = v.Bulge,
                        StartWidth = v.StartWidth,
                        EndWidth = v.EndWidth,
                    };

                    polylineVertexes.Add(vertex);
                }
            }
            
            Polyline2D polyline2D = new Polyline2D(polylineVertexes, polyline.Flags.HasFlag(PolylineTypeFlags.ClosedPolylineOrClosedPolygonMeshInM))
            {
                SmoothType = polyline.SmoothType,
                Thickness = polyline.Thickness,
                Elevation = polyline.Elevation,
                Normal = polyline.Normal,
                Flags = polyline.Flags
            };

            polyline2D.XData.AddRange(polyline.XData.Values);

            return polyline2D;
        }

        private Polyline3D ReadPolyline3D(Polyline polyline)
        {
            // Polyline3D, the vertexes are expressed in world coordinates
            List<Vector3> polyline3dVertexes = new List<Vector3>();

            if (polyline.Flags.HasFlag(PolylineTypeFlags.SplineFit))
            {
                foreach (Vertex v in polyline.Vertexes)
                {
                    // the vertex list will only store the vertexes of the original polyline
                    if (v.Flags.HasFlag(VertexTypeFlags.SplineFrameControlPoint))
                    {
                        polyline3dVertexes.Add(v.Position);
                    }
                }
            }
            else
            {
                foreach (Vertex v in polyline.Vertexes)
                {
                    // the polyline vertex list will only store the vertexes of the original 
                    if (v.Flags.HasFlag(VertexTypeFlags.Polyline3DVertex))
                    {
                        polyline3dVertexes.Add(v.Position);
                    }
                }
            }
            
            Polyline3D polyline3D = new Polyline3D(polyline3dVertexes, polyline.Flags.HasFlag(PolylineTypeFlags.ClosedPolylineOrClosedPolygonMeshInM))
            {
                SmoothType = polyline.SmoothType,
                Normal = polyline.Normal,
                Flags = polyline.Flags
            };

            polyline3D.XData.AddRange(polyline.XData.Values);

            return polyline3D;
        }

        private PolyfaceMesh ReadPolyfaceMesh(Polyline polyline)
        {
            // PolyfaceMesh, the vertexes are expressed in world coordinates
            //the vertex list created contains vertex and face information
            List<Vector3> polyfaceVertexes = new List<Vector3>();
            List<PolyfaceMeshFace> polyfaceFaces = new List<PolyfaceMeshFace>();
            foreach (Vertex v in polyline.Vertexes)
            {
                if (v.Flags.HasFlag(VertexTypeFlags.PolyfaceMeshVertex | VertexTypeFlags.Polygon3DMeshVertex))
                {
                    polyfaceVertexes.Add(v.Position);
                }
                else if (v.Flags.HasFlag(VertexTypeFlags.PolyfaceMeshVertex))
                {
                    try
                    {
                        polyfaceFaces.Add(new PolyfaceMeshFace(v.VertexIndexes)
                        {
                            Layer = v.Layer,
                            Color = v.Color
                        });
                    }
                    catch (ArgumentException exception)
                    {
                        throw new FormatException("Invalid POLYFACE face vertex indices.", exception);
                    }
                }
            }
            
            if (polyfaceVertexes.Count < 3)
            {
                throw new FormatException("The polyface must contain at least three vertexes.");
            }

            if (polyfaceFaces.Count == 0)
            {
                throw new FormatException("The polyface must contain at least one face.");
            }

            // Header counts are advisory, and face records may precede coordinates.
            // Resolve signed indices against the complete coordinate sequence.
            foreach (PolyfaceMeshFace face in polyfaceFaces)
            {
                try { face.ValidateVertexIndexes(polyfaceVertexes.Count); }
                catch (ArgumentException exception)
                {
                    throw new FormatException("POLYFACE face references a missing vertex.", exception);
                }
            }

            PolyfaceMesh pMesh = new PolyfaceMesh(polyfaceVertexes, polyfaceFaces)
            {
                Normal = polyline.Normal,
                Flags = polyline.Flags
            };

            pMesh.XData.AddRange(polyline.XData.Values);

            return pMesh;
        }

        private PolygonMesh ReadPolygonMesh(Polyline polyline)
        {
            // Groups 71/72 describe the ordinary grid, or the spline control grid.
            // Groups 73/74 describe generated surface samples and are not grid counts.
            if (polyline.M < 2 || polyline.M > 256 || polyline.N < 2 || polyline.N > 256)
                throw new InvalidDataException("POLYGONMESH groups 71/72 require M and N between 2 and 256.");

            bool fitted = polyline.Flags.HasFlag(PolylineTypeFlags.SplineFit);
            if (polyline.SmoothType != PolylineSmoothType.NoSmooth &&
                polyline.SmoothType != PolylineSmoothType.Quadratic &&
                polyline.SmoothType != PolylineSmoothType.Cubic &&
                polyline.SmoothType != PolylineSmoothType.BezierSurface)
                throw new InvalidDataException("POLYGONMESH group 75 has an unsupported surface type.");
            if (fitted != (polyline.SmoothType != PolylineSmoothType.NoSmooth))
                throw new InvalidDataException("POLYGONMESH groups 70/75 disagree about spline fitting.");

            int expected = checked((int) polyline.M * polyline.N);
            int count = 0;
            VertexTypeFlags gridFlags = fitted
                ? VertexTypeFlags.Polygon3DMeshVertex | VertexTypeFlags.SplineFrameControlPoint
                : VertexTypeFlags.Polygon3DMeshVertex;
            VertexTypeFlags sampleFlags = VertexTypeFlags.Polygon3DMeshVertex | VertexTypeFlags.SplineVertexFromSplineFitting;
            foreach (Vertex vertex in polyline.Vertexes)
            {
                if (vertex.Flags == gridFlags)
                {
                    if (++count > expected)
                        throw new InvalidDataException("POLYGONMESH groups 71/72 contain more grid VERTEX coordinates than M x N.");
                }
                else if (!fitted || vertex.Flags != sampleFlags)
                    throw new InvalidDataException("POLYGONMESH VERTEX group 70 does not describe the expected grid or fitted sample.");
            }
            if (count != expected)
                throw new InvalidDataException("POLYGONMESH groups 71/72 require exactly M x N grid VERTEX coordinates.");

            // Allocate only after the bounded declaration and actual selected count agree.
            Vector3[] polygonMeshVertexes = new Vector3[expected];
            int ordinal = 0;
            foreach (Vertex vertex in polyline.Vertexes)
            {
                if (vertex.Flags != gridFlags) continue;
                polygonMeshVertexes[ordinal / polyline.N + (ordinal % polyline.N) * polyline.M] = vertex.Position;
                ordinal++;
            }
            PolygonMesh pMesh = new PolygonMesh(polyline.M, polyline.N, polygonMeshVertexes)
            {
                SmoothType = polyline.SmoothType,
                Normal = polyline.Normal,
                Flags = polyline.Flags
            };
            // Omitted density groups retain the model's default. Explicit recovered
            // values follow the existing minimum of three generated samples.
            if (fitted && polyline.DensityM != 0) pMesh.DensityU = Math.Max((short) 3, polyline.DensityM);
            if (fitted && polyline.DensityN != 0) pMesh.DensityV = Math.Max((short) 3, polyline.DensityN);
            if (pMesh.SmoothType == PolylineSmoothType.BezierSurface) pMesh.ValidateSurface();
            pMesh.XData.AddRange(polyline.XData.Values);
            return pMesh;
        }

        private EntityObject ReadPolyline()
        {
            if (this.chunk.Code == 100 && this.chunk.ReadString() == SubclassMarker.PolyfaceMesh)
                return this.ReadStoredPolyfaceMesh();
            if (this.chunk.Code == 100 && this.chunk.ReadString() == SubclassMarker.Polyline2D)
                return this.ReadStoredPolyline2D();
            // the entity Polyline in DXF can actually hold four kinds of entities
            // 1. 3D polyline is the generic polyline
            // 2. Polygon mesh
            // 3. Polyface mesh
            // 4. 2D polylines is the old way of writing polylines the AutoCAD2000 and newer use LwPolylines to define a 2D polyline
            //    this way of reading 2d polylines is here for compatibility reasons with older DXF versions.
            //    SplineFit and CurveFit 2D polylines are always saved as a 2D polyline
            PolylineTypeFlags flags = PolylineTypeFlags.OpenPolyline;
            PolylineSmoothType smoothType = PolylineSmoothType.NoSmooth;
            short surfaceType = 0;
            double elevation = 0.0;
            double thickness = 0.0;
            double defaultStartWidth = 0.0;
            double defaultEndWidth = 0.0;
            Vector3 normal = Vector3.UnitZ;
            short m = 0;
            short n = 0;
            short densityM = 0;
            short densityN = 0;
            short storedDensityM = 0, storedDensityN = 0;
            List<Vertex> vertexes = new List<Vertex>();
            List<XData> xData = new List<XData>();
            
            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 30:
                        elevation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        defaultStartWidth = this.chunk.ReadDouble();
                        if (defaultStartWidth < 0.0)
                        {
                            defaultStartWidth = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 41:
                        defaultEndWidth = this.chunk.ReadDouble();
                        if (defaultEndWidth < 0.0)
                        {
                            defaultEndWidth = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (PolylineTypeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        m = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        n = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        densityM = this.chunk.ReadShort();
                        storedDensityM = densityM;
                        if (densityM < 3 || densityM > 201)
                        {
                            densityM = (short) (this.doc.DrawingVariables.SurfU + 1);
                        }
                        this.chunk.Next();
                        break;
                    case 74:
                        densityN = this.chunk.ReadShort();
                        storedDensityN = densityN;
                        if (densityN < 3 || densityN > 201)
                        {
                            densityN = (short) (this.doc.DrawingVariables.SurfV + 1);
                        }
                        this.chunk.Next();
                        break;
                    case 75:
                        short smooth = this.chunk.ReadShort();
                        surfaceType = smooth;
                        smoothType = (PolylineSmoothType) smooth;
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (smoothType == PolylineSmoothType.NoSmooth && ((int)flags & ~129) == 8)
                return this.ReadStoredPolylineSequence(flags, normal, xData);
            if (surfaceType == 0 && ((int)flags & ~33) == 16)
                return this.ReadStoredPolygonMeshSequence(flags, normal, xData, m, n, storedDensityM, storedDensityN);

            //begin to read the vertex list (although it is not recommended the vertex list might have 0 entries)
            while (this.chunk.ReadString() != DxfObjectCode.EndSequence)
            {
                if (this.chunk.ReadString() == DxfObjectCode.Vertex)
                {
                    Vertex vertex = this.ReadVertex(flags.HasFlag(PolylineTypeFlags.PolyfaceMesh), defaultStartWidth, defaultEndWidth);
                    vertexes.Add(vertex);
                }
                else throw new FormatException("A POLYLINE vertex sequence requires SEQEND.");
            }

            // read the end sequence object until a new element is found
            // this information is not needed
            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        this.chunk.Next();
                        break;
                    case 8:
                        // the polyline EndSequence layer should be the same as the polyline layer
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            Polyline polyline = new Polyline
            {
                SubclassMarker = SubclassMarker.PolygonMesh,
                Vertexes = vertexes,
                Normal = normal,
                Elevation = elevation,
                Thickness = thickness,
                Flags = flags,
                SmoothType = smoothType,
                M = m,
                N = n,
                DensityM = densityM,
                DensityN = densityN
            };
            polyline.XData.AddRange(xData);

            if (flags.HasFlag(PolylineTypeFlags.Polyline3D))
            {
                return this.ReadPolyline3D(polyline);
            }
            if (flags.HasFlag(PolylineTypeFlags.PolyfaceMesh))
            {
                return this.ReadPolyfaceMesh(polyline);
            }
            if (flags.HasFlag(PolylineTypeFlags.PolygonMesh))
            {
                polyline.SmoothType = (PolylineSmoothType) surfaceType;
                return this.ReadPolygonMesh(polyline);
            }
               
            return this.ReadPolyline2D(polyline); 
        }

        private Vertex ReadVertex(bool polyface, double defaultStartWidth = 0.0, double defaultEndWidth = 0.0)
        {
            string handle = string.Empty;
            Layer layer = null;
            AciColor color = null;
            Linetype linetype = Linetype.ByLayer;
            Vector3 position = new Vector3();
            double startWidth = defaultStartWidth;
            double endWidth = defaultEndWidth;
            double bulge = 0.0;
            short[] vertexIndexes = new short[4];
            int indexSlots = 0;
            bool duplicateIndex = false;
            int privateGroupDepth = 0;
            bool publicSubclass = true;
            bool extendedData = false;
            VertexTypeFlags flags = VertexTypeFlags.Polyline2DVertex;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                // Private POLYFACE child metadata is not part of the public face grammar.
                // Keep private 70/71-74 values from becoming flags or geometry indices.
                if (polyface)
                {
                    if (extendedData) { this.chunk.Next(); continue; }
                    if (this.chunk.Code == 102)
                    {
                        string control = this.chunk.ReadString();
                        if (control.StartsWith("{", StringComparison.Ordinal)) privateGroupDepth++;
                        else if (control == "}" && privateGroupDepth > 0) privateGroupDepth--;
                        this.chunk.Next(); continue;
                    }
                    if (privateGroupDepth > 0) { this.chunk.Next(); continue; }
                    if (this.chunk.Code == 1001) { extendedData = true; this.chunk.Next(); continue; }
                    if (this.chunk.Code == 100)
                    {
                        string subclass = this.chunk.ReadString();
                        publicSubclass = subclass == SubclassMarker.Entity || subclass == SubclassMarker.Vertex ||
                            subclass == SubclassMarker.PolyfaceMeshVertex || subclass == SubclassMarker.PolyfaceMeshFace;
                        this.chunk.Next(); continue;
                    }
                    if (!publicSubclass) { this.chunk.Next(); continue; }
                }
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 8:
                        string layerName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        layer = this.GetLayer(layerName);
                        this.chunk.Next();
                        break;
                    case 62: //ACI color code
                        if (color == null || !color.UseTrueColor)
                        {
                            color = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        }
                        this.chunk.Next();
                        break;
                    case 420: //the entity uses true color
                        color = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 6:
                        string linetypeName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        linetype = this.GetLinetype(linetypeName);
                        this.chunk.Next();
                        break;
                    case 10:
                        position.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        position.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        position.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        startWidth = this.chunk.ReadDouble();
                        if (startWidth < 0.0)
                        {
                            startWidth = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 41:
                        endWidth = this.chunk.ReadDouble();
                        if (endWidth < 0.0)
                        {
                            endWidth = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 42:
                        bulge = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (VertexTypeFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                    case 72:
                    case 73:
                    case 74:
                        int slot = this.chunk.Code - 71;
                        duplicateIndex |= (indexSlots & (1 << slot)) != 0;
                        indexSlots |= 1 << slot;
                        vertexIndexes[slot] = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (polyface && privateGroupDepth != 0)
                throw new FormatException("Unclosed private POLYFACE vertex control group.");
            bool isFace = polyface && flags.HasFlag(VertexTypeFlags.PolyfaceMeshVertex) && !flags.HasFlag(VertexTypeFlags.Polygon3DMeshVertex);
            if (isFace && duplicateIndex)
                throw new FormatException("A POLYFACE face contains a duplicate vertex-index group.");
            int activeIndexes = 0;
            while (activeIndexes < vertexIndexes.Length && vertexIndexes[activeIndexes] != 0) activeIndexes++;
            if (isFace) Array.Resize(ref vertexIndexes, activeIndexes);

            return new Vertex
            {
                Flags = flags,
                Position = position,
                StartWidth = startWidth,
                Bulge = bulge,
                Color = color,
                EndWidth = endWidth,
                Layer = layer,
                Linetype = linetype,
                VertexIndexes = vertexIndexes,
                Handle = handle
            };
        }

        private Text ReadText()
        {
            string textString = string.Empty;
            double height = 0.0;
            double width = 1.0;
            double widthFactor = 1.0;
            double rotation = 0.0;
            bool hasRotation = false;
            double obliqueAngle = 0.0;
            double thickness = 0.0;
            TextStyle style = TextStyle.Default;
            Vector3 firstAlignmentPoint = Vector3.Zero;
            Vector3 secondAlignmentPoint = Vector3.Zero;
            bool hasSecondAlignmentPoint = false;
            Vector3 normal = Vector3.UnitZ;
            short horizontalAlignment = 0;
            short verticalAlignment = 0;
            bool isBackward = false;
            bool isUpsideDown = false;

            List<XData> xData = new List<XData>();
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Text;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 1:
                        textString = this.chunk.ReadString();
                        this.chunk.Next();
                        break;
                    case 39:
                        thickness = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 10:
                        firstAlignmentPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        firstAlignmentPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        firstAlignmentPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        secondAlignmentPoint.X = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 21:
                        secondAlignmentPoint.Y = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 31:
                        secondAlignmentPoint.Z = this.chunk.ReadDouble();
                        hasSecondAlignmentPoint = true;
                        this.chunk.Next();
                        break;
                    case 40:
                        height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        widthFactor = this.chunk.ReadDouble();
                        if (widthFactor < 0.01) widthFactor = 0.01;
                        else if (widthFactor > 100.0) widthFactor = 100.0;
                        this.chunk.Next();
                        break;
                    case 50:
                        rotation = this.chunk.ReadDouble();
                        hasRotation = true;
                        this.chunk.Next();
                        break;
                    case 51:
                        obliqueAngle = MathHelper.NormalizeAngle(this.chunk.ReadDouble());
                        if (obliqueAngle > 180.0)
                        {
                            obliqueAngle -= 360.0;
                        }
                        if (obliqueAngle < -85.0 || obliqueAngle > 85.0)
                        {
                            obliqueAngle = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 7:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.TextStyle;
                        }
                        style = this.GetTextStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 71:
                        short textGeneration = this.chunk.ReadShort();
                        isBackward = (textGeneration & 2) != 0;
                        isUpsideDown = (textGeneration & 4) != 0;
                        this.chunk.Next();
                        break;
                    case 72:
                        horizontalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        verticalAlignment = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            TextAlignment alignment = ObtainAlignment(horizontalAlignment, verticalAlignment);

            Vector3 ocsBasePoint;

            switch (alignment)
            {
                case TextAlignment.BaselineLeft:
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                case TextAlignment.Fit:
                case TextAlignment.Aligned:
                    width = hasSecondAlignmentPoint ? (secondAlignmentPoint - firstAlignmentPoint).Modulus() : 1.0;
                    if (width <= 0.0)
                    {
                        width = 1.0;
                    }
                    if (!hasRotation && hasSecondAlignmentPoint)
                    {
                        Vector2 alignDelta = new Vector2(secondAlignmentPoint.X - firstAlignmentPoint.X, secondAlignmentPoint.Y - firstAlignmentPoint.Y);
                        if (!Vector2.Equals(Vector2.Zero, alignDelta, 0.0))
                        {
                            rotation = Vector2.Angle(alignDelta) * MathHelper.RadToDeg;
                        }
                    }
                    ocsBasePoint = firstAlignmentPoint;
                    break;
                default:
                    ocsBasePoint = hasSecondAlignmentPoint ? secondAlignmentPoint : firstAlignmentPoint;
                    break;
            }

            height = this.ResolveTextHeight(height, style);
            textString = this.DecodeEncodedNonAsciiCharacters(textString);
            Text text = new Text
            {
                Value = textString,
                Height = height,
                Width = width,
                WidthFactor = widthFactor,
                Rotation = rotation,
                ObliqueAngle = obliqueAngle,
                Thickness = thickness,
                IsBackward = isBackward,
                IsUpsideDown = isUpsideDown,
                Style = style,
                Position = MathHelper.Transform(ocsBasePoint, normal, CoordinateSystem.Object, CoordinateSystem.World),
                Normal = normal,
                Alignment = alignment
            };

            text.XData.AddRange(xData);

            return text;
        }

        private MText ReadMText()
        {
            Vector3 insertionPoint = Vector3.Zero;
            Vector3 direction = Vector3.UnitX;
            Vector3 normal = Vector3.UnitZ;
            double height = 0.0;
            double rectangleWidth = 0.0;
            double lineSpacing = 1.0;
            double rotation = 0.0;
            bool isRotationDefined = false;
            bool hasInsertion = false, hasDirection = false, hasWidth = false;
            MTextAttachmentPoint attachmentPoint = MTextAttachmentPoint.TopLeft;
            MTextLineSpacingStyle spacingStyle = MTextLineSpacingStyle.AtLeast;
            MTextDrawingDirection drawingDirection = MTextDrawingDirection.ByStyle;
            TextStyle style = TextStyle.Default;
            var textChunks = new StringBuilder();
            List<XData> xData = new List<XData>();
            MTextBackgroundFill background = null;
            MTextColumns columns = null;
            double? definedHeight = null;
            bool publicSubclass = true;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.MText;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                if (publicSubclass)
                {
                    if (this.TryReadMTextColumnTag(ref columns, ref definedHeight)) continue;
                    if (this.TryReadMTextBackground(ref background))
                    {
                        this.chunk.Next();
                        continue;
                    }
                }
                switch (this.chunk.Code)
                {
                    case 1:
                        textChunks.Append(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 3:
                        textChunks.Append(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 10:
                        hasInsertion = true;
                        insertionPoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        insertionPoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 30:
                        insertionPoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        // Orientation convenience fields are ordered: a later
                        // direction replaces group 50, and a later group 50
                        // replaces the direction. Column height packets are
                        // consumed above and never participate in this choice.
                        isRotationDefined = false;
                        hasDirection = true;
                        direction.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        isRotationDefined = false;
                        direction.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 31:
                        isRotationDefined = false;
                        direction.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 40:
                        height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        hasWidth = true;
                        rectangleWidth = this.chunk.ReadDouble();
                        if (rectangleWidth < 0.0)
                        {
                            rectangleWidth = 0.0;
                        }
                        this.chunk.Next();
                        break;
                    case 44:
                        lineSpacing = this.chunk.ReadDouble();
                        if (lineSpacing < 0.25 || lineSpacing > 4.0)
                        {
                            lineSpacing = 1.0;
                        }
                        this.chunk.Next();
                        break;
                    case 50: // even if the AutoCAD DXF documentation says that the rotation is in radians, this is wrong this value is in degrees
                        isRotationDefined = true;
                        rotation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 7:
                        string styleName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        if (string.IsNullOrEmpty(styleName))
                        {
                            styleName = this.doc.DrawingVariables.TextStyle;
                        }
                        style = this.GetTextStyle(styleName);
                        this.chunk.Next();
                        break;
                    case 71:
                        attachmentPoint = (MTextAttachmentPoint) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        drawingDirection = (MTextDrawingDirection)this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 73:
                        spacingStyle = (MTextLineSpacingStyle) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    case 101:
                        if (columns != null) throw new InvalidDataException("Mixed MTEXT column representations.");
                        columns = this.ReadMTextEmbeddedColumns();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            string textString = this.DecodeEncodedNonAsciiCharacters(textChunks.ToString());
            if (!this.isBinary)
            {
                // text DXF files stores the tabs as ^I in the MText texts, they will be replaced by the standard tab character
                textString = textString.Replace("^I", "\t");
                // "^J" undocumented code in MText, they will be replaced by the standard end paragraph command "\P"
                textString = textString.Replace("^J", "\\P");
            }

            if (spacingStyle == MTextLineSpacingStyle.Default || spacingStyle == MTextLineSpacingStyle.Multiple)
            {
                spacingStyle = MTextLineSpacingStyle.AtLeast;
            }

            if (columns != null && columns.Storage == MTextColumnStorage.Embedded)
            {
                if (!hasInsertion && columns.EmbeddedInsertionPoint.HasValue) insertionPoint = columns.EmbeddedInsertionPoint.Value;
                if (!hasDirection && !isRotationDefined && columns.EmbeddedTextDirection.HasValue) direction = columns.EmbeddedTextDirection.Value;
                if (!hasWidth && columns.EmbeddedReferenceWidth.HasValue) rectangleWidth = columns.EmbeddedReferenceWidth.Value;
                definedHeight = columns.DefinedHeight;
            }
            Vector3 ocsDirection = MathHelper.Transform(direction, normal, CoordinateSystem.World, CoordinateSystem.Object);

            height = this.ResolveTextHeight(height, style);

            MText entity = new MText
            {
                Value = textString,
                Position = insertionPoint,
                Height = height,
                RectangleWidth = rectangleWidth,
                Style = style,
                LineSpacingFactor = lineSpacing,
                AttachmentPoint = attachmentPoint,
                LineSpacingStyle = spacingStyle,
                DrawingDirection = drawingDirection,
                BackgroundFill = background,
                Columns = columns,
                DefinedHeight = definedHeight,
                Rotation = isRotationDefined ? rotation : Vector2.Angle(new Vector2(ocsDirection.X, ocsDirection.Y))*MathHelper.RadToDeg,
                Normal = normal,
            };

            entity.XData.AddRange(xData);
            if (columns != null && columns.Storage == MTextColumnStorage.Direct) columns.DefinedHeight = definedHeight ?? 0;
            this.ReadMTextColumnXData(entity);

            return entity;
        }

        private Hatch ReadHatch()
        {
            string name = string.Empty;
            HatchFillType fill = HatchFillType.SolidFill;
            double elevation = 0.0;
            Vector3 normal = Vector3.UnitZ;
            HatchPattern pattern = null;
            HatchGradientData gradient = null;
            double patternAngle = 0.0;
            double patternScale = 1.0;
            HatchType patternType = HatchType.UserDefined;
            HatchStyle patternStyle = HatchStyle.Normal;
            bool isDouble = false;
            List<HatchPatternLineData> patternLines = null;
            bool associative = false;
            List<HatchBoundaryPath> paths = new List<HatchBoundaryPath>();
            bool hasBoundaryCount = false;
            List<XData> xData = new List<XData>();
            List<Vector2> seedPoints = null;
            double? pixelSize = null;
            bool publicSubclass = true;

            this.chunk.Next();

            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    publicSubclass = this.chunk.ReadString() == SubclassMarker.Hatch;
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 30:
                        elevation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 210:
                        normal.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 220:
                        normal.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 230:
                        normal.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 91:
                        if (hasBoundaryCount)
                            throw this.InvalidHatchPathData("duplicate group-91 boundary list");
                        hasBoundaryCount = true;
                        paths = this.ReadHatchBoundaryPaths(this.chunk.ReadInt());
                        break;
                    case 92:
                    case 93:
                        throw this.InvalidHatchPathData("path data outside the declared group-91 boundary list");
                    case 70:
                        // Solid fill flag
                        fill = (HatchFillType) this.chunk.ReadShort();
                        //if (fill == HatchFillType.SolidFill) name = PredefinedHatchPatternName.Solid;
                        this.chunk.Next();
                        break;
                    case 71:
                        // Associativity flag (associative = 1; non-associative = 0); for MPolygon, solid-fill flag (has solid fill = 1; lacks solid fill = 0)
                        if (this.chunk.ReadShort() != 0)
                            associative = true;
                        this.chunk.Next();
                        break;
                    // Metadata belongs to the complete HATCH record, not to a
                    // group-75-prefixed suffix. Counted packets still own their data.
                    case 52:
                        patternAngle = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 41:
                        patternScale = this.chunk.ReadDouble();
                        if (patternScale <= 0.0)
                            patternScale = 1.0; // retain the existing import policy
                        this.chunk.Next();
                        break;
                    case 75:
                        patternStyle = (HatchStyle) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 76:
                        patternType = (HatchType) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 77:
                        short doubleFlag = this.chunk.ReadShort();
                        if (doubleFlag != 0 && doubleFlag != 1)
                            throw new InvalidDataException(string.Format(
                                "Invalid HATCH double-pattern flag for group code 77 at position {0}: expected 0 or 1.",
                                this.chunk.CurrentPosition));
                        isDouble = doubleFlag == 1;
                        this.chunk.Next();
                        break;
                    case 78:
                        if (patternLines != null)
                            throw this.InvalidHatchPatternData("duplicate group-78 definition list");
                        patternLines = this.ReadHatchPatternDefinitionLine(this.chunk.ReadShort());
                        break;
                    case 53:
                    case 43:
                    case 44:
                    case 45:
                    case 46:
                    case 79:
                    case 49:
                        throw this.InvalidHatchPatternData("pattern field outside its declared line or dash count");
                    case 450:
                    case 451:
                    case 452:
                    case 453:
                    case 460:
                    case 461:
                    case 462:
                    case 470:
                    case 463:
                    case 63:
                    case 421:
                    case 431:
                        this.ReadHatchGradientTag(ref gradient);
                        break;
                    case 47:
                        this.ReadHatchPixelSize(ref pixelSize);
                        break;
                    case 98:
                        this.ReadHatchSeedPoints(ref seedPoints);
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(this.GetApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (gradient != null)
                pattern = this.CreateHatchGradientPattern(gradient);

            // Retain metadata and identity even when a producer supplies no boundaries.
            // Export validity is checked separately, before destination writes.

            if (pattern == null)
                pattern = new HatchPattern(name);
            // Group 52 applies only to pattern fills; gradient rotation comes
            // from group 460 and has already been converted from radians.
            if (!(pattern is HatchGradientPattern))
                pattern.Angle = patternAngle;
            pattern.Scale = patternScale;
            pattern.Type = patternType;
            pattern.Style = patternStyle;
            pattern.IsDouble = isDouble;
            pattern.Fill = fill;
            if (patternLines != null)
                foreach (HatchPatternLineData line in patternLines)
                    pattern.LineDefinitions.Add(line.ToPatternLine(patternScale, patternAngle));

            Hatch entity = new Hatch(pattern, new List<HatchBoundaryPath>(), associative)
            {
                Elevation = elevation,
                Normal = normal,
                PixelSize = pixelSize
            };

            entity.SeedPoints.Clear();
            if (seedPoints != null)
                foreach (Vector2 seed in seedPoints) entity.SeedPoints.Add(seed);

            this.hatchToPaths.Add(entity, paths);

            entity.XData.AddRange(xData);

            // here is where DXF stores the pattern origin
            Vector2 origin = Vector2.Zero;
            if (entity.XData.TryGetValue(ApplicationRegistry.DefaultName, out XData patternOrigin))
            {
                int index = HatchPatternXData.FindOrigin(patternOrigin.XDataRecord);
                if (index >= 0)
                    origin = new Vector2((double) patternOrigin.XDataRecord[index].Value,
                        (double) patternOrigin.XDataRecord[index + 1].Value);
            }
            pattern.Origin = origin;

            return entity;
        }

        private List<HatchBoundaryPath> ReadHatchBoundaryPaths(int numPaths)
        {
            if (numPaths < 0) throw this.InvalidHatchPathData("negative group-91 path count");
            // Grow only after complete packets are consumed. A declared count is
            // never an allocation size or a license to scan subsequent entities.
            List<HatchBoundaryPath> paths = new List<HatchBoundaryPath>();
            this.ReadNextHatchEdgeTag();
            for (int i = 0; i < numPaths; i++)
            {
                if (this.chunk.Code != 92)
                    throw this.InvalidHatchPathData("expected group code 92 for path " + i);
                HatchBoundaryPathTypeFlags pathType = (HatchBoundaryPathTypeFlags) this.chunk.ReadInt();
                HatchBoundaryPath path;
                if (pathType.HasFlag(HatchBoundaryPathTypeFlags.Polyline))
                    path = this.ReadEdgePolylineBoundaryPath();
                else
                {
                    this.ReadNextHatchEdgeTag();
                    if (this.chunk.Code != 93)
                        throw this.InvalidHatchPathData("expected group code 93 after non-polyline path flags");
                    path = this.ReadEdgeBoundaryPath(this.chunk.ReadInt());
                }
                path.PathType = pathType;
                paths.Add(path);
            }
            return paths;
        }

        private InvalidDataException InvalidHatchPathData(string detail)
        {
            return new InvalidDataException(string.Format(
                "Invalid HATCH boundary path list at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, detail));
        }

        private HatchBoundaryPath ReadEdgePolylineBoundaryPath()
        {
            this.ReadNextHatchPolylineTag();
            // Validate the advertised flag, but use each actual optional group 42 to retain
            // producer data even when a zero has-bulge flag disagrees with the payload.
            bool closed;
            int vertexCount;
            this.ReadHatchPolylineHeader(out closed, out vertexCount);

            // Counts describe the input, not trusted allocation sizes. Grow only as complete
            // vertices are consumed so truncated or forged counts cannot preallocate arrays.
            List<Vector3> vertexes = new List<Vector3>();
            for (int i = 0; i < vertexCount; i++)
            {
                this.RequireHatchPolylineCode(10);
                double x = this.chunk.ReadDouble();
                this.ReadNextHatchPolylineTag();
                this.RequireHatchPolylineCode(20);
                double y = this.chunk.ReadDouble();
                this.ReadNextHatchPolylineTag();
                double bulge = 0.0;
                if (this.chunk.Code == 42)
                {
                    bulge = this.chunk.ReadDouble();
                    this.ReadNextHatchPolylineTag();
                }
                vertexes.Add(new Vector3(x, y, bulge));
            }

            int referenceCount = this.ReadHatchPolylineCount(97);
            this.ReadNextHatchPolylineTag();
            List<string> references = new List<string>();
            for (int i = 0; i < referenceCount; i++)
            {
                this.RequireHatchPolylineCode(330);
                references.Add(this.chunk.ReadHex());
                this.ReadNextHatchPolylineTag();
            }
            // Do not let the enclosing entity parser silently skip over excess list data.
            if (this.chunk.Code == 10 || this.chunk.Code == 20 || this.chunk.Code == 42 ||
                this.chunk.Code == 72 || this.chunk.Code == 73 || this.chunk.Code == 93 ||
                this.chunk.Code == 97 || this.chunk.Code == 330)
                throw this.InvalidHatchPolylineData("unexpected data after the counted polyline lists");

            HatchBoundaryPath.Polyline poly = new HatchBoundaryPath.Polyline
            {
                IsClosed = closed,
                Vertexes = vertexes.ToArray()
            };
            HatchBoundaryPath path = new HatchBoundaryPath(new List<HatchBoundaryPath.Edge> { poly });
            this.hatchContours.Add(path, references);
            return path;
        }

        private void ReadNextHatchPolylineTag()
        {
            do { this.chunk.Next(); } while (this.chunk.Code == 999);
        }

        private void RequireHatchPolylineCode(short code)
        {
            if (this.chunk.Code != code)
                throw this.InvalidHatchPolylineData("expected group code " + code);
        }

        private bool ReadHatchPolylineFlag(short code)
        {
            this.RequireHatchPolylineCode(code);
            short value = this.chunk.ReadShort();
            if (value != 0 && value != 1)
                throw this.InvalidHatchPolylineData("expected a flag of zero or one");
            return value != 0;
        }

        private int ReadHatchPolylineCount(short code)
        {
            this.RequireHatchPolylineCode(code);
            int value = this.chunk.ReadInt();
            if (value < 0) throw this.InvalidHatchPolylineData("expected a nonnegative list count");
            return value;
        }

        private InvalidDataException InvalidHatchPolylineData(string detail)
        {
            return new InvalidDataException(string.Format(
                "Invalid HATCH polyline boundary at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, detail));
        }

        private HatchBoundaryPath ReadEdgeBoundaryPath(int numEdges)
        {
            if (numEdges < 0) throw this.InvalidHatchEdgeData("negative edge count");
            List<HatchBoundaryPath.Edge> edges = new List<HatchBoundaryPath.Edge>();
            this.ReadNextHatchEdgeTag();
            for (int i = 0; i < numEdges; i++)
            {
                this.RequireHatchEdgeCode(72);
                short kind = this.chunk.ReadShort();
                if (kind < 1 || kind > 4)
                    throw this.InvalidHatchEdgeData("unsupported edge type " + kind);
                this.ReadNextHatchEdgeTag();
                switch ((HatchBoundaryPath.EdgeType) kind)
                {
                    case HatchBoundaryPath.EdgeType.Line:
                    case HatchBoundaryPath.EdgeType.Arc:
                    case HatchBoundaryPath.EdgeType.Ellipse:
                        edges.Add(this.ReadHatchScalarEdge((HatchBoundaryPath.EdgeType) kind));
                        break;
                    case HatchBoundaryPath.EdgeType.Spline:
                        edges.Add(this.ReadHatchSplineEdge());
                        break;
                }
            }

            int referenceCount = this.ReadHatchEdgeCount(97);
            List<string> references = new List<string>();
            for (int i = 0; i < referenceCount; i++)
            {
                this.RequireHatchEdgeCode(330);
                references.Add(this.chunk.ReadHex());
                this.ReadNextHatchEdgeTag();
            }
            if (this.chunk.Code == 72 || this.chunk.Code == 97 || this.chunk.Code == 330)
                throw this.InvalidHatchEdgeData("excess edge or source-reference data");
            HatchBoundaryPath path = new HatchBoundaryPath(edges);
            this.hatchContours.Add(path, references);
            return path;
        }

        private HatchBoundaryPath.Spline ReadHatchSplineEdge()
        {
            int degree, knotCount, controlCount;
            bool rational, periodic;
            this.ReadHatchSplineHeader(out degree, out rational, out periodic, out knotCount, out controlCount);
            // Only consumed data grows these collections, never a producer-controlled capacity.
            List<double> knots = new List<double>();
            for (int i = 0; i < knotCount; i++) knots.Add(this.ReadHatchEdgeDouble(40));
            List<Vector3> controls = new List<Vector3>();
            for (int i = 0; i < controlCount; i++)
            {
                Vector2 point = this.ReadHatchEdgePoint(10, 20);
                double weight = this.chunk.Code == 42 ? this.ReadHatchEdgeDouble(42) : 1.0;
                controls.Add(new Vector3(point.X, point.Y, weight));
            }

            HatchBoundaryPath.Spline spline = new HatchBoundaryPath.Spline
            {
                Degree = (short) degree,
                IsRational = rational,
                IsPeriodic = periodic,
                Knots = knots.ToArray(),
                ControlPoints = controls.ToArray()
            };
            // This fit-packet boundary is the existing typed 2010+ export profile;
            // the following group 97 belongs to source-boundary references.
            if (this.doc.DrawingVariables.AcadVer >= DxfVersion.AutoCad2010)
            {
                int fitCount = this.ReadHatchEdgeCount(97);
                for (int i = 0; i < fitCount; i++) spline.FitPoints.Add(this.ReadHatchEdgePoint(11, 21));
                while (this.chunk.Code == 12 || this.chunk.Code == 13)
                {
                    if (this.chunk.Code == 12)
                    {
                        if (spline.StartTangent.HasValue) throw this.InvalidHatchEdgeData("duplicate spline start tangent");
                        spline.StartTangent = this.ReadHatchEdgePoint(12, 22);
                    }
                    else
                    {
                        if (spline.EndTangent.HasValue) throw this.InvalidHatchEdgeData("duplicate spline end tangent");
                        spline.EndTangent = this.ReadHatchEdgePoint(13, 23);
                    }
                }
            }
            try { HatchSplineData.Validate(spline); }
            catch (ArgumentException error) { throw this.InvalidHatchEdgeData(error.Message); }
            return spline;
        }

        private void ReadNextHatchEdgeTag()
        {
            do { this.chunk.Next(); } while (this.chunk.Code == 999);
        }

        private void RequireHatchEdgeCode(short code)
        {
            if (this.chunk.Code != code)
                throw this.InvalidHatchEdgeData("expected group code " + code);
        }

        private double ReadHatchEdgeDouble(short code)
        {
            this.RequireHatchEdgeCode(code);
            double value = this.chunk.ReadDouble();
            this.ReadNextHatchEdgeTag();
            return value;
        }

        private Vector2 ReadHatchEdgePoint(short xCode, short yCode)
        {
            double x = this.ReadHatchEdgeDouble(xCode);
            double y = this.ReadHatchEdgeDouble(yCode);
            return new Vector2(x, y);
        }

        private int ReadHatchEdgeCount(short code)
        {
            this.RequireHatchEdgeCode(code);
            int value = this.chunk.ReadInt();
            if (value < 0) throw this.InvalidHatchEdgeData("negative list count");
            this.ReadNextHatchEdgeTag();
            return value;
        }

        private bool ReadHatchEdgeFlag(short code)
        {
            this.RequireHatchEdgeCode(code);
            short value = this.chunk.ReadShort();
            if (value != 0 && value != 1) throw this.InvalidHatchEdgeData("expected a flag of zero or one");
            this.ReadNextHatchEdgeTag();
            return value != 0;
        }

        private InvalidDataException InvalidHatchEdgeData(string detail)
        {
            return new InvalidDataException(string.Format(CultureInfo.InvariantCulture,
                "Invalid HATCH edge boundary at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, detail));
        }

        private void ReadHatchSeedPoints(ref List<Vector2> seedPoints)
        {
            if (seedPoints != null)
                throw this.InvalidHatchSeedData("duplicate group-98 list");
            int count = this.chunk.ReadInt();
            if (count < 0)
                throw this.InvalidHatchSeedData("negative group-98 count");

            // Allocate from consumed input, never from a producer-controlled capacity.
            List<Vector2> values = new List<Vector2>();
            this.ReadNextHatchSeedTag();
            for (int i = 0; i < count; i++)
            {
                if (this.chunk.Code != 10)
                    throw this.InvalidHatchSeedData("expected group 10 for seed X");
                double x = this.chunk.ReadDouble();
                this.ReadNextHatchSeedTag();
                if (this.chunk.Code != 20)
                    throw this.InvalidHatchSeedData("expected group 20 for seed Y");
                double y = this.chunk.ReadDouble();
                values.Add(new Vector2(x, y));
                this.ReadNextHatchSeedTag();
            }
            seedPoints = values;
        }

        private void ReadNextHatchSeedTag()
        {
            do { this.chunk.Next(); } while (this.chunk.Code == 999);
        }

        private InvalidDataException InvalidHatchSeedData(string detail)
        {
            return new InvalidDataException(string.Format(CultureInfo.InvariantCulture,
                "Invalid HATCH seed-point data at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, detail));
        }

        private void ReadHatchPixelSize(ref double? pixelSize)
        {
            double value = this.chunk.ReadDouble();
            if (pixelSize.HasValue || value < 0.0)
                throw new InvalidDataException(string.Format(
                    "Invalid HATCH pixel size for group code 47 at position {0}: expected one nonnegative value.",
                    this.chunk.CurrentPosition));
            pixelSize = value;
            this.chunk.Next();
        }

        // Gradient scalar fields belong to the complete HATCH record. Only the
        // repeated color stops are ordered: each group 463 begins one stop. This
        // bounded accumulator permits late counts/markers without allocating from
        // untrusted group 453 or consuming a following entity/XData record.
        private sealed class HatchGradientData
        {
            public int Fields;
            public int Kind;
            public int Reserved;
            public int Mode;
            public int ColorCount;
            public double Angle;
            public double Shift;
            public double Tint;
            public string Name;
            public readonly List<HatchGradientColorData> Colors = new List<HatchGradientColorData>();
        }

        private sealed class HatchGradientColorData
        {
            public double Position;
            public short? Index;
            public bool HasRgb;
            public AciColor Color;
        }

        private void ReadHatchGradientTag(ref HatchGradientData data)
        {
            if (data == null)
                data = new HatchGradientData();
            int field;
            switch (this.chunk.Code)
            {
                case 450: field = 1; break;
                case 451: field = 2; break;
                case 452: field = 4; break;
                case 453: field = 8; break;
                case 460: field = 16; break;
                case 461: field = 32; break;
                case 462: field = 64; break;
                case 470: field = 128; break;
                default: field = 0; break;
            }
            if ((data.Fields & field) != 0)
                throw this.InvalidHatchGradientData("duplicate scalar field");
            data.Fields |= field;
            switch (this.chunk.Code)
            {
                case 450: data.Kind = this.chunk.ReadInt(); break;
                case 451: data.Reserved = this.chunk.ReadInt(); break;
                case 452: data.Mode = this.chunk.ReadInt(); break;
                case 453: data.ColorCount = this.chunk.ReadInt(); break;
                case 460: data.Angle = this.chunk.ReadDouble(); break;
                case 461: data.Shift = this.chunk.ReadDouble(); break;
                case 462: data.Tint = this.chunk.ReadDouble(); break;
                case 470: data.Name = this.chunk.ReadString(); break;
                case 463:
                    if (data.Colors.Count == 2)
                        throw this.InvalidHatchGradientData("more than two group-463 color stops");
                    data.Colors.Add(new HatchGradientColorData { Position = this.chunk.ReadDouble() });
                    break;
                case 63:
                case 421:
                case 431:
                    if (data.Colors.Count == 0)
                        throw this.InvalidHatchGradientData("color component without a preceding group-463 stop");
                    HatchGradientColorData color = data.Colors[data.Colors.Count - 1];
                    if (this.chunk.Code == 63)
                    {
                        if (color.Index.HasValue)
                            throw this.InvalidHatchGradientData("duplicate ACI component in a color stop");
                        color.Index = this.chunk.ReadShort(); // retain presence/value independently of RGB
                    }
                    else if (this.chunk.Code == 421)
                    {
                        if (color.HasRgb)
                            throw this.InvalidHatchGradientData("duplicate RGB component in a color stop");
                        color.Color = AciColor.FromTrueColor(this.chunk.ReadInt());
                        color.HasRgb = true;
                    }
                    else
                    {
                        // Group 431 is an optional gradient color book name; consume cleanly.
                        this.chunk.ReadString();
                    }
                    break;
            }
            this.chunk.Next();
        }

        private HatchGradientPattern CreateHatchGradientPattern(HatchGradientData data)
        {
            // Minimal solid-hatch marker (450=0 with no color stops) may omit optional gradient fields.
            if ((data.Fields & 1) != 0 && data.Kind == 0 && data.ColorCount == 0 && data.Colors.Count == 0)
                return null;
            if (data.Fields != 255)
                throw this.InvalidHatchGradientData("expected exactly one of each group 450, 451, 452, 453, 460, 461, 462 and 470");
            if (data.Kind != 0 && data.Kind != 1)
                throw this.InvalidHatchGradientData("group code 450 must be zero or one");
            if (data.ColorCount != (data.Kind == 0 ? 0 : 2) || data.Colors.Count != data.ColorCount)
                throw this.InvalidHatchGradientData("group code 453 must declare zero colors for solid or exactly two gradient stops");
            // A solid marker requires the fields to exist, but their values are
            // ignored by the format. Do not impose gradient dialog constraints.
            if (data.Kind == 0)
                return null;
            if (data.Reserved != 0)
                throw this.InvalidHatchGradientData("unsupported reserved value for group code 451");
            if (data.Mode != 0 && data.Mode != 1)
                throw this.InvalidHatchGradientData("group code 452 must be zero or one");
            if (data.Shift < 0.0 || data.Shift > 1.0)
                throw this.InvalidHatchGradientData("group code 461 shift must be between zero and one", "shift");
            if (data.Tint < 0.0 || data.Tint > 1.0)
                throw this.InvalidHatchGradientData("group code 462 tint must be between zero and one", "tint");
            for (int i = 0; i < data.Colors.Count; i++)
                if (!data.Colors[i].HasRgb || data.Colors[i].Position != i)
                    throw this.InvalidHatchGradientData("expected group-463 values zero then one, each with one group-421 RGB value");

            if (!StringEnum<HatchGradientPatternType>.IsStringDefined(data.Name, StringComparison.OrdinalIgnoreCase))
                throw this.InvalidHatchGradientData("unsupported gradient name for group code 470");
            HatchGradientPatternType type = StringEnum<HatchGradientPatternType>.Parse(data.Name, StringComparison.OrdinalIgnoreCase);
            return new HatchGradientPattern(data.Colors[0].Color, data.Colors[1].Color, data.Mode == 1, data.Tint, type)
            {
                Shift = data.Shift,
                Angle = data.Angle*MathHelper.RadToDeg,
                Color1AciIndex = data.Colors[0].Index,
                Color2AciIndex = data.Colors[1].Index
            };
        }

        private InvalidDataException InvalidHatchGradientData(string reason, string context = "data")
        {
            return new InvalidDataException(string.Format(CultureInfo.InvariantCulture,
                "Invalid HATCH gradient {3} at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, reason, context));
        }

        private List<HatchPatternLineData> ReadHatchPatternDefinitionLine(short numLines)
        {
            if (numLines < 0)
                throw this.InvalidHatchPatternData("negative group-78 line count");

            // Counts constrain the grammar; they are never trusted allocation sizes.
            List<HatchPatternLineData> lineDefinitions = new List<HatchPatternLineData>();
            this.ReadNextHatchPatternTag();
            for (int i = 0; i < numLines; i++)
            {
                if (this.chunk.Code != 53)
                    throw this.InvalidHatchPatternData("expected group 53 to start the next pattern line");
                double angle = this.chunk.ReadDouble();
                this.ReadNextHatchPatternTag();

                Vector2 origin = Vector2.Zero;
                Vector2 delta = Vector2.Zero;
                List<double> dashes = new List<double>();
                int fields = 0;
                // Scalar order within a group-53 line is not significant. The dash
                // list remains explicitly delimited by group 79 and its count.
                while (fields != 31)
                {
                    int field;
                    switch (this.chunk.Code)
                    {
                        case 43: field = 1; break;
                        case 44: field = 2; break;
                        case 45: field = 4; break;
                        case 46: field = 8; break;
                        case 79: field = 16; break;
                        default:
                            throw this.InvalidHatchPatternData("expected unconsumed line fields 43, 44, 45, 46 and 79");
                    }
                    if ((fields & field) != 0)
                        throw this.InvalidHatchPatternData("duplicate scalar or dash-count field in one pattern line");
                    fields |= field;

                    switch (this.chunk.Code)
                    {
                        case 43: origin.X = this.chunk.ReadDouble(); this.ReadNextHatchPatternTag(); break;
                        case 44: origin.Y = this.chunk.ReadDouble(); this.ReadNextHatchPatternTag(); break;
                        case 45: delta.X = this.chunk.ReadDouble(); this.ReadNextHatchPatternTag(); break;
                        case 46: delta.Y = this.chunk.ReadDouble(); this.ReadNextHatchPatternTag(); break;
                        case 79:
                            short numSegments = this.chunk.ReadShort();
                            if (numSegments < 0)
                                throw this.InvalidHatchPatternData("negative group-79 dash count");
                            this.ReadNextHatchPatternTag();
                            for (int j = 0; j < numSegments; j++)
                            {
                                if (this.chunk.Code != 49)
                                    throw this.InvalidHatchPatternData("expected group 49 for the next dash length");
                                dashes.Add(this.chunk.ReadDouble());
                                this.ReadNextHatchPatternTag();
                            }
                            break;
                    }
                }

                lineDefinitions.Add(new HatchPatternLineData(angle, origin, delta, dashes));
            }
            return lineDefinitions;
        }

        // Store unnormalized wire angles and geometry until global angle/scale are
        // known. Passing through the public Angle setter here would normalize too early.
        private sealed class HatchPatternLineData
        {
            private readonly double angle;
            private readonly Vector2 origin;
            private readonly Vector2 delta;
            private readonly List<double> dashes;

            public HatchPatternLineData(double angle, Vector2 origin, Vector2 delta, List<double> dashes)
            {
                this.angle = angle;
                this.origin = origin;
                this.delta = delta;
                this.dashes = dashes;
            }

            public HatchPatternLineDefinition ToPatternLine(double patternScale, double patternAngle)
            {
                // DXF stores global pattern data; the public model uses PAT-local data.
                // Keep the established arithmetic, but apply it exactly once at record end.
                double sinOrigin = Math.Sin(patternAngle*MathHelper.DegToRad);
                double cosOrigin = Math.Cos(patternAngle*MathHelper.DegToRad);
                Vector2 localOrigin = new Vector2(
                    cosOrigin*this.origin.X/patternScale + sinOrigin*this.origin.Y/patternScale,
                    -sinOrigin*this.origin.X/patternScale + cosOrigin*this.origin.Y/patternScale);
                double sinDelta = Math.Sin(this.angle*MathHelper.DegToRad);
                double cosDelta = Math.Cos(this.angle*MathHelper.DegToRad);
                Vector2 localDelta = new Vector2(
                    cosDelta*this.delta.X/patternScale + sinDelta*this.delta.Y/patternScale,
                    -sinDelta*this.delta.X/patternScale + cosDelta*this.delta.Y/patternScale);
                HatchPatternLineDefinition result = new HatchPatternLineDefinition
                {
                    Angle = this.angle - patternAngle,
                    Origin = localOrigin,
                    Delta = localDelta
                };
                foreach (double dash in this.dashes)
                    result.DashPattern.Add(dash/patternScale);
                return result;
            }
        }

        private void ReadNextHatchPatternTag()
        {
            do { this.chunk.Next(); } while (this.chunk.Code == 999);
        }

        private InvalidDataException InvalidHatchPatternData(string detail)
        {
            return new InvalidDataException(string.Format(CultureInfo.InvariantCulture,
                "Invalid HATCH pattern definition at group code {0}, position {1}: {2}.",
                this.chunk.Code, this.chunk.CurrentPosition, detail));
        }

        #endregion

        #region object methods

        private void CreateObjectCollection(DictionaryObject namedDict)
        {
            string groupsHandle = null;
            string layoutsHandle = null;
            string mlineStylesHandle = null;
            string imageDefsHandle = null;
            string underlayDgnDefsHandle = null;
            string underlayDwfDefsHandle = null;
            string underlayPdfDefsHandle = null;
            foreach (KeyValuePair<string, string> entry in namedDict.Entries)
            {
                switch (entry.Value)
                {
                    case DxfObjectCode.GroupDictionary:
                        groupsHandle = entry.Key;
                        break;
                    case DxfObjectCode.LayoutDictionary:
                        layoutsHandle = entry.Key;
                        break;
                    case DxfObjectCode.MLineStyleDictionary:
                        mlineStylesHandle = entry.Key;
                        break;
                    case DxfObjectCode.ImageDefDictionary:
                        imageDefsHandle = entry.Key;
                        break;
                    case DxfObjectCode.UnderlayDgnDefinitionDictionary:
                        underlayDgnDefsHandle = entry.Key;
                        break;
                    case DxfObjectCode.UnderlayDwfDefinitionDictionary:
                        underlayDwfDefsHandle = entry.Key;
                        break;
                    case DxfObjectCode.UnderlayPdfDefinitionDictionary:
                        underlayPdfDefsHandle = entry.Key;
                        break;
                }
            }

            // create the collections with the provided handles
            this.doc.Groups = new Groups(this.doc, groupsHandle);
            this.doc.Layouts = new Layouts(this.doc, layoutsHandle);
            this.doc.Layouts.XData.AddRange(namedDict.XData.Values);
            this.doc.MlineStyles = new MLineStyles(this.doc, mlineStylesHandle);
            this.doc.ImageDefinitions = new ImageDefinitions(this.doc, imageDefsHandle);
            this.doc.UnderlayDgnDefinitions = new UnderlayDgnDefinitions(this.doc, underlayDgnDefsHandle);
            this.doc.UnderlayDwfDefinitions = new UnderlayDwfDefinitions(this.doc, underlayDwfDefsHandle);
            this.doc.UnderlayPdfDefinitions = new UnderlayPdfDefinitions(this.doc, underlayPdfDefsHandle);
        }

        private void UpdateObjectCollectionHandles(DictionaryObject namedDict)
        {
            foreach (KeyValuePair<string, string> entry in namedDict.Entries)
            {
                switch (entry.Value)
                {
                    case DxfObjectCode.GroupDictionary:
                        this.ReassignCollectionHandle(this.doc.Groups, entry.Key);
                        break;
                    case DxfObjectCode.LayoutDictionary:
                        this.ReassignCollectionHandle(this.doc.Layouts, entry.Key);
                        break;
                    case DxfObjectCode.MLineStyleDictionary:
                        this.ReassignCollectionHandle(this.doc.MlineStyles, entry.Key);
                        break;
                    case DxfObjectCode.ImageDefDictionary:
                        this.ReassignCollectionHandle(this.doc.ImageDefinitions, entry.Key);
                        break;
                    case DxfObjectCode.UnderlayDgnDefinitionDictionary:
                        this.ReassignCollectionHandle(this.doc.UnderlayDgnDefinitions, entry.Key);
                        break;
                    case DxfObjectCode.UnderlayDwfDefinitionDictionary:
                        this.ReassignCollectionHandle(this.doc.UnderlayDwfDefinitions, entry.Key);
                        break;
                    case DxfObjectCode.UnderlayPdfDefinitionDictionary:
                        this.ReassignCollectionHandle(this.doc.UnderlayPdfDefinitions, entry.Key);
                        break;
                }
            }
            this.doc.Layouts?.XData.AddRange(namedDict.XData.Values);
        }

        private void ReassignCollectionHandle(DxfObject collection, string newHandle)
        {
            if (collection == null || string.IsNullOrEmpty(newHandle)) return;
            if (string.Equals(collection.Handle, newHandle, StringComparison.OrdinalIgnoreCase)) return;
            if (this.doc.AddedObjects.ContainsKey(newHandle)) return;
            if (!string.IsNullOrEmpty(collection.Handle))
            {
                this.doc.AddedObjects.Remove(collection.Handle);
            }
            collection.Handle = newHandle;
            this.doc.AddedObjects.Add(newHandle, collection);
        }

        private RasterVariables ReadRasterVariables()
        {
            RasterVariables variables = new RasterVariables(this.doc);
            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        variables.Handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 70:
                        variables.DisplayFrame = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 71:
                        variables.DisplayQuality = (ImageDisplayQuality) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 72:
                        variables.Units = (ImageUnits) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        if (this.chunk.Code >= 1000 && this.chunk.Code <= 1071)
                            throw new Exception("The extended data of an entity must start with the application registry code.");
                        this.chunk.Next();
                        break;
                }
            }

            variables.XData.AddRange(xData);

            return variables;
        }

        private Action ReadImageDefinitionDeferred(SourceRecordIdentity source)
        {
            string handle = null;
            string ownerHandle = null;
            string reactorOwnerHandle = null;
            string file = string.Empty;
            double width = 0, height = 0;
            double wPixel = 0.0;
            double hPixel = 0.0;
            ImageResolutionUnits units = ImageResolutionUnits.Unitless;
            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 1:
                        file = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 10:
                        width = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        height = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        wPixel = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        hPixel = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 102:
                        string groupMarker = this.chunk.ReadString();
                        if (groupMarker.Equals("{ACAD_REACTORS", StringComparison.OrdinalIgnoreCase))
                        {
                            this.chunk.Next();
                            while (this.chunk.Code != 0)
                            {
                                if (this.chunk.Code == 102)
                                {
                                    string marker = this.chunk.ReadString();
                                    if (marker == "}")
                                    {
                                        this.chunk.Next();
                                        break;
                                    }
                                    if (marker.StartsWith("{", StringComparison.Ordinal))
                                    {
                                        this.SkipControlGroup();
                                        continue;
                                    }
                                }
                                if (this.chunk.Code == 330 && string.IsNullOrEmpty(reactorOwnerHandle))
                                {
                                    reactorOwnerHandle = this.chunk.ReadHex();
                                }
                                this.chunk.Next();
                            }
                        }
                        else if (groupMarker.StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        break;
                    case 281:
                        units = (ImageResolutionUnits) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 330:
                        ownerHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        if (this.chunk.Code >= 1000 && this.chunk.Code <= 1071)
                        {
                            throw new Exception("The extended data of an entity must start with the application registry code.");
                        }
                        this.chunk.Next();
                        break;
                }
            }

            if (string.IsNullOrEmpty(file))
            {
                file = FileNotValid + ".JPG";
            }

            if (file.IndexOfAny(Path.GetInvalidPathChars()) != -1)
            {
                file = FileNotValid + ".JPG";
            }

            return () =>
            {
                string resolvedOwner = !string.IsNullOrEmpty(ownerHandle) ? ownerHandle : reactorOwnerHandle;
                string name = null;
                if (!string.IsNullOrEmpty(resolvedOwner) &&
                    this.dictionaries.TryGetValue(resolvedOwner, out DictionaryObject imageDefDict) &&
                    !string.IsNullOrEmpty(handle))
                {
                    imageDefDict.Entries.TryGetValue(handle, out name);
                }
                if (string.IsNullOrEmpty(name) &&
                    !string.IsNullOrEmpty(handle) &&
                    !string.IsNullOrEmpty(this.doc.ImageDefinitions?.Handle) &&
                    this.dictionaries.TryGetValue(this.doc.ImageDefinitions.Handle, out DictionaryObject fallbackDict))
                {
                    fallbackDict.Entries.TryGetValue(handle, out name);
                }

                // IMAGEDEF is named by an object-dictionary key, not a symbol-table
                // entry. ImageDefinition deliberately permits punctuation that table
                // names reject, so retain the key instead of discarding its target.
                if (string.IsNullOrEmpty(name))
                {
                    return;
                }

                // The documentation says that this is the size of one pixel in AutoCAD units, but it seems that this is always the size of one pixel in millimeters
                // this value is used to calculate the image resolution in DPI or DPC, and the default image size.
                // The documentation in this regard and its relation with the final image size in drawing units is a complete nonsense
                int imgWidth = width >= 1.0 && width <= int.MaxValue ? (int) width : 1;
                int imgHeight = height >= 1.0 && height <= int.MaxValue ? (int) height : 1;
                double safeWPixel = wPixel > 0.0 && !double.IsNaN(wPixel) && !double.IsInfinity(wPixel) ? wPixel : 1.0;
                double safeHPixel = hPixel > 0.0 && !double.IsNaN(hPixel) && !double.IsInfinity(hPixel) ? hPixel : 1.0;
                double factor = UnitHelper.ConversionFactor((ImageUnits) units, DrawingUnits.Millimeters);
                double hRes = factor / safeWPixel;
                double vRes = factor / safeHPixel;
                if (hRes <= 0.0 || double.IsNaN(hRes) || double.IsInfinity(hRes)) hRes = 1.0;
                if (vRes <= 0.0 || double.IsNaN(vRes) || double.IsInfinity(vRes)) vRes = 1.0;
                ImageDefinition imageDefinition = new ImageDefinition(name, file, imgWidth, hRes, imgHeight, vRes, units)
                {
                    Handle = handle
                };
                imageDefinition.XData.AddRange(xData);

                if (string.IsNullOrEmpty(imageDefinition.Handle))
                {
                    return;
                }

                if (!this.imgDefHandles.ContainsKey(imageDefinition.Handle))
                {
                    this.imgDefHandles.Add(imageDefinition.Handle, imageDefinition);
                }
                this.RecordSourceObject(imageDefinition, source);
                this.doc.ImageDefinitions.Add(imageDefinition, false);
            };
        }

        private ImageDefinitionReactor ReadImageDefReactor()
        {
            string handle = null;
            string imgOwner = null;

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 330:
                        imgOwner = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            return new ImageDefinitionReactor(imgOwner)
            {
                Handle = handle
            };
        }

        private MLineStyle ReadMLineStyle()
        {
            string handle = null;
            string name = string.Empty;
            string description = string.Empty;
            AciColor fillColor = AciColor.ByLayer;
            double startAngle = 90.0;
            double endAngle = 90.0;
            MLineStyleFlags flags = MLineStyleFlags.None;
            List<MLineStyleElement> elements = new List<MLineStyleElement>();
            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 2:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 3:
                        description = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 62:
                        if (!fillColor.UseTrueColor)
                        {
                            fillColor = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                        }
                        this.chunk.Next();
                        break;
                    case 420:
                        fillColor = AciColor.FromTrueColor(this.chunk.ReadInt());
                        this.chunk.Next();
                        break;
                    case 70:
                        flags = (MLineStyleFlags) this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 51:
                        startAngle = this.chunk.ReadDouble();
                        if (startAngle < 10.0 || startAngle > 170.0)
                        {
                            startAngle = 90.0;
                        }
                        this.chunk.Next();
                        break;
                    case 52:
                        endAngle = this.chunk.ReadDouble();
                        if (endAngle < 10.0 || endAngle > 170.0)
                        {
                            endAngle = 90.0;
                        }
                        this.chunk.Next();
                        break;
                    case 71:
                        short numElements = this.chunk.ReadShort();                       
                        elements = this.ReadMLineStyleElements(numElements);
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            if (elements.Count == 0)
            {
                elements.Add(new MLineStyleElement(0.5));
                elements.Add(new MLineStyleElement(-0.5));
            }

            MLineStyle style = new MLineStyle(name, elements, description)
            {
                Handle = handle,
                FillColor = fillColor,
                Flags = flags,
                StartAngle = startAngle,
                EndAngle = endAngle
            };

            style.XData.AddRange(xData);
            return style;
        }

        private List<MLineStyleElement> ReadMLineStyleElements(short numElements)
        {
            this.chunk.Next();

            if (numElements <= 0)
            {
                return new List<MLineStyleElement> {new MLineStyleElement(0.5), new MLineStyleElement(-0.5)};
            }
            
            List<MLineStyleElement> elements = new List<MLineStyleElement>();

            for (short i = 0; i < numElements && this.chunk.Code == 49; i++)
            {
                double offset = this.chunk.ReadDouble(); // code 49
                this.chunk.Next();

                AciColor color = AciColor.ByLayer;
                Linetype linetype = Linetype.ByLayer;
                while (this.chunk.Code == 62 || this.chunk.Code == 420 || this.chunk.Code == 6)
                {
                    switch (this.chunk.Code)
                    {
                        case 62:
                            if (!color.UseTrueColor)
                            {
                                color = SafeAciColorFromCadIndex(this.chunk.ReadShort(), AciColor.ByLayer);
                            }
                            this.chunk.Next();
                            break;
                        case 420:
                            color = AciColor.FromTrueColor(this.chunk.ReadInt());
                            this.chunk.Next();
                            break;
                        case 6:
                            string linetypeName = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                            linetype = this.GetLinetype(linetypeName);
                            this.chunk.Next();
                            break;
                    }
                }

                MLineStyleElement element = new MLineStyleElement(offset)
                {
                    Color = color,
                    Linetype = linetype
                };

                elements.Add(element);
            }

            if (elements.Count == 0)
            {
                elements.Add(new MLineStyleElement(0.5));
                elements.Add(new MLineStyleElement(-0.5));
            }

            return elements;
        }

        private Action ReadGroupDeferred(SourceRecordIdentity source)
        {
            string handle = null;
            string ownerHandle = null;
            string description = string.Empty;
            bool isUnnamed = true;
            bool isSelectable = true;
            List<string> entities = new List<string>();
            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 102:
                        if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        break;
                    case 330:
                        ownerHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 300:
                        description = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        isUnnamed = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 71:
                        isSelectable = this.chunk.ReadShort() != 0;
                        this.chunk.Next();
                        break;
                    case 340:
                        string entity = this.chunk.ReadHex();
                        entities.Add(entity);
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            return () =>
            {
                string name = null;
                if (!string.IsNullOrEmpty(ownerHandle) &&
                    this.dictionaries.TryGetValue(ownerHandle, out DictionaryObject dict) &&
                    !string.IsNullOrEmpty(handle))
                {
                    dict.Entries.TryGetValue(handle, out name);
                }
                if (string.IsNullOrEmpty(name) &&
                    !string.IsNullOrEmpty(handle) &&
                    !string.IsNullOrEmpty(this.doc.Groups?.Handle) &&
                    this.dictionaries.TryGetValue(this.doc.Groups.Handle, out DictionaryObject fallbackDict))
                {
                    fallbackDict.Entries.TryGetValue(handle, out name);
                }

                if (string.IsNullOrEmpty(name))
                {
                    return;
                }

                // we need to keep track of the group names generated
                if (isUnnamed)
                {
                    this.CheckGroupName(name);
                    if (string.IsNullOrEmpty(name))
                    {
                        return;
                    }
                }
                else
                {
                    if (!TableObject.IsValidName(name))
                    {
                        return;
                    }
                }

                Group group = new Group(name, false)
                {
                    Handle = handle,
                    Description = description,
                    IsUnnamed = isUnnamed,
                    IsSelectable = isSelectable
                };
                group.XData.AddRange(xData);

                // the group entities will be processed later
                this.groupEntities.Add(group, entities);
                this.RecordSourceObject(group, source);
                this.doc.Groups.Add(group, false);
            };
        }

        private Layout ReadLayout()
        {
            PlotSettings plot = new PlotSettings();
            string handle = null;
            string name = string.Empty;
            short? controlFlags = null;
            short? tabOrder = null;
            short ucsOrthographicType = 0;
            Vector2 minLimit = new Vector2(-20.0, -7.5);
            Vector2 maxLimit = new Vector2(277.0, 202.5);
            Vector3 basePoint = Vector3.Zero;
            Vector3 minExtents = new Vector3(25.7, 19.5, 0.0);
            Vector3 maxExtents = new Vector3(231.3, 175.5, 0.0);
            double elevation = 0;
            Vector3 ucsOrigin = Vector3.Zero;
            Vector3 ucsXAxis = Vector3.UnitX;
            Vector3 ucsYAxis = Vector3.UnitY;
            string ownerRecordHandle = null;
            string lastActiveViewportHandle = null;
            string namedUcsHandle = null;
            string baseUcsHandle = null;
            List<XData> xData = new List<XData>();

            string dxfCode = this.chunk.ReadString();
            this.chunk.Next();

            while (this.chunk.Code != 100)
            {
                switch (this.chunk.Code)
                {
                    case 0:
                        throw new Exception(string.Format("Premature end of object {0} definition.", dxfCode));
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 102:
                        this.ReadExtensionDictionaryGroup();
                        if (this.chunk.Code != 0) this.chunk.Next();
                        break;
                    case 330:
                        //string owner = this.chunk.ReadHandle();
                        this.chunk.Next();
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            bool publicSubclass = true;
            while (this.chunk.Code != 0)
            {
                if (this.chunk.Code == 100)
                {
                    string marker = this.chunk.ReadString();
                    if (marker == SubclassMarker.PlotSettings)
                    {
                        plot = this.ReadPlotSettings();
                        publicSubclass = true;
                    }
                    else
                    {
                        publicSubclass = marker == SubclassMarker.Layout;
                    }
                    this.chunk.Next();
                    continue;
                }
                if (!publicSubclass && this.chunk.Code != 1001)
                {
                    this.chunk.Next();
                    continue;
                }
                switch (this.chunk.Code)
                {
                    case 1:
                        name = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 70:
                        controlFlags = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 71:
                        tabOrder = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 76:
                        ucsOrthographicType = this.chunk.ReadShort();
                        this.chunk.Next();
                        break;
                    case 10:
                        minLimit.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 20:
                        minLimit.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 11:
                        maxLimit.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 21:
                        maxLimit.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 12:
                        basePoint.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 22:
                        basePoint.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 32:
                        basePoint.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 14:
                        minExtents.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 24:
                        minExtents.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 34:
                        minExtents.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 15:
                        maxExtents.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 25:
                        maxExtents.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 35:
                        maxExtents.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 146:
                        elevation = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 13:
                        ucsOrigin.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 23:
                        ucsOrigin.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 33:
                        ucsOrigin.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 16:
                        ucsXAxis.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 26:
                        ucsXAxis.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 36:
                        ucsXAxis.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 17:
                        ucsYAxis.X = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 27:
                        ucsYAxis.Y = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 37:
                        ucsYAxis.Z = this.chunk.ReadDouble();
                        this.chunk.Next();
                        break;
                    case 330:
                        ownerRecordHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 331:
                        string h331 = this.chunk.ReadHex();
                        lastActiveViewportHandle = string.IsNullOrEmpty(h331) || h331 == "0" ? null : h331;
                        this.chunk.Next();
                        break;
                    case 345:
                        string h345 = this.chunk.ReadHex();
                        namedUcsHandle = string.IsNullOrEmpty(h345) || h345 == "0" ? null : h345;
                        this.chunk.Next();
                        break;
                    case 346:
                        string h346 = this.chunk.ReadHex();
                        baseUcsHandle = string.IsNullOrEmpty(h346) || h346 == "0" ? null : h346;
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            BlockRecord ownerRecord;
            if (!string.IsNullOrEmpty(handle))
            {
                if (this.blockRecordPointerToLayout.TryGetValue(handle, out ownerRecord))
                {
                    this.blockRecordPointerToLayout.Remove(handle);
                }
                else
                {
                    ownerRecord = this.doc.GetObjectByHandle(ownerRecordHandle) as BlockRecord;
                }
            }
            else
            {
                ownerRecord = this.doc.GetObjectByHandle(ownerRecordHandle) as BlockRecord;
            }

            if (ownerRecord != null)
            {
                if (this.doc.Blocks.GetReferences(ownerRecord.Name).Count > 0)
                {
                    ownerRecord = null; // the block is already in use
                }
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            Layout layout = new Layout(name)
            {
                PlotSettings = plot,
                Handle = handle,
                MinLimit = minLimit,
                MaxLimit = maxLimit,
                BasePoint = basePoint,
                MinExtents = minExtents,
                MaxExtents = maxExtents,
                Elevation = elevation,
                UcsOrigin = ucsOrigin,
                UcsXAxis = ucsXAxis,
                UcsYAxis = ucsYAxis,
                ControlFlags = controlFlags,
                UcsOrthographicType = ucsOrthographicType,
                LastActiveViewportHandle = lastActiveViewportHandle,
                NamedUcsHandle = namedUcsHandle,
                BaseUcsHandle = baseUcsHandle,
                AssociatedBlock = ownerRecord == null ? null : this.GetBlock(ownerRecord.Name)
            };

            if (layout.IsPaperSpace)
            {
                if (tabOrder.HasValue && tabOrder.Value > 0)
                {
                    layout.TabOrder = tabOrder.Value;
                }
                else
                {
                    layout.TabOrder = (short) ((this.doc.Layouts?.Count ?? 0) + 1);
                }
            }

            layout.XData.AddRange(xData);
            return layout;
        }

        private PlotSettings ReadPlotSettings()
        {
            var tags = new List<DxfTag> { new DxfTag(100, SubclassMarker.PlotSettings) };
            this.chunk.Next();
            while (this.chunk.Code != 100 && this.chunk.Code != 0)
            {
                if (this.chunk.Code != 999) tags.Add(new DxfTag(this.chunk.Code, this.chunk.Value));
                this.chunk.Next();
            }
            if (this.chunk.Code != 100 || this.chunk.ReadString() != SubclassMarker.Layout)
                throw new FormatException("Embedded plot settings must be followed by the AcDbLayout subclass.");
            PlotSettings settings = this.ParsePlotSettings(tags, out string shadeHandle);
            this.outputShadeReferences.Add(Tuple.Create(settings, shadeHandle));
            return settings;
        }

        private Action ReadUnderlayDefinitionDeferred(UnderlayType type, SourceRecordIdentity source)
        {
            string handle = null;
            string ownerHandle = null;
            string file = string.Empty;
            string page = string.Empty;

            List<XData> xData = new List<XData>();

            this.chunk.Next();
            while (this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    case 5:
                        handle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 1:
                        file = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 2:
                        page = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        this.chunk.Next();
                        break;
                    case 102:
                        if (this.chunk.ReadString().StartsWith("{", StringComparison.Ordinal))
                        {
                            this.SkipControlGroup();
                        }
                        else
                        {
                            this.chunk.Next();
                        }
                        break;
                    case 330:
                        ownerHandle = this.chunk.ReadHex();
                        this.chunk.Next();
                        break;
                    case 1001:
                        string appId = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        XData data = this.ReadXDataRecord(CreateApplicationRegistry(appId));
                        xData.Add(data);
                        break;
                    default:
                        this.chunk.Next();
                        break;
                }
            }

            if (string.IsNullOrEmpty(file))
            {
                file = FileNotValid;
            }

            if (file.IndexOfAny(Path.GetInvalidPathChars()) != -1)
            {
                file = FileNotValid;
            }

            return () =>
            {
                string name = null;
                if (!string.IsNullOrEmpty(ownerHandle) &&
                    this.dictionaries.TryGetValue(ownerHandle, out DictionaryObject underlayDefDict) &&
                    !string.IsNullOrEmpty(handle))
                {
                    underlayDefDict.Entries.TryGetValue(handle, out name);
                }
                if (string.IsNullOrEmpty(name) && !string.IsNullOrEmpty(handle))
                {
                    string collectionHandle = type == UnderlayType.DGN ? this.doc.UnderlayDgnDefinitions?.Handle :
                                              type == UnderlayType.DWF ? this.doc.UnderlayDwfDefinitions?.Handle :
                                              this.doc.UnderlayPdfDefinitions?.Handle;
                    if (!string.IsNullOrEmpty(collectionHandle) &&
                        this.dictionaries.TryGetValue(collectionHandle, out DictionaryObject fallbackDict))
                    {
                        fallbackDict.Entries.TryGetValue(handle, out name);
                    }
                }

                if (string.IsNullOrEmpty(name) || !TableObject.IsValidName(name))
                {
                    return;
                }

                UnderlayDefinition underlayDef;
                string resolvedFile = file;
                string ext = Path.GetExtension(resolvedFile);
                switch (type)
                {
                    case UnderlayType.DGN:
                        if (!ext.Equals(".DGN", StringComparison.OrdinalIgnoreCase))
                        {
                            resolvedFile = Path.ChangeExtension(FileNotValid, ".DGN");
                        }
                        underlayDef = new UnderlayDgnDefinition(name, resolvedFile)
                        {
                            Handle = handle,
                            Layout = page
                        };
                        break;
                    case UnderlayType.DWF:
                        if (!ext.Equals(".DWF", StringComparison.OrdinalIgnoreCase) &&
                            !ext.Equals(".DWFX", StringComparison.OrdinalIgnoreCase))
                        {
                            resolvedFile = Path.ChangeExtension(FileNotValid, ".DWF");
                        }
                        underlayDef = new UnderlayDwfDefinition(name, resolvedFile)
                        {
                            Handle = handle,
                            Sheet = page
                        };
                        break;
                    case UnderlayType.PDF:
                        if (!ext.Equals(".PDF", StringComparison.OrdinalIgnoreCase))
                        {
                            resolvedFile = Path.ChangeExtension(FileNotValid, ".PDF");
                        }
                        underlayDef = new UnderlayPdfDefinition(name, resolvedFile)
                        {
                            Handle = handle,
                            Page = page
                        };
                        break;
                    default:
                        throw new NullReferenceException("Underlay reference definition.");
                }

                if (string.IsNullOrEmpty(underlayDef.Handle))
                {
                    return;
                }

                if (!this.underlayDefHandles.ContainsKey(underlayDef.Handle))
                {
                    this.underlayDefHandles.Add(underlayDef.Handle, underlayDef);
                }

                underlayDef.XData.AddRange(xData);
                this.RecordSourceObject(underlayDef, source);

                switch (type)
                {
                    case UnderlayType.DGN:
                        this.doc.UnderlayDgnDefinitions.Add((UnderlayDgnDefinition) underlayDef, false);
                        break;
                    case UnderlayType.DWF:
                        this.doc.UnderlayDwfDefinitions.Add((UnderlayDwfDefinition) underlayDef, false);
                        break;
                    case UnderlayType.PDF:
                        this.doc.UnderlayPdfDefinitions.Add((UnderlayPdfDefinition) underlayDef, false);
                        break;
                }
            };
        }

        #endregion

        #region private methods

        private void ReadUnknowData()
        {
            do
            {
                this.chunk.Next();
            }
            while (this.chunk.Code != 0);
        }

        private void PostProcesses()
        {           
            // post process the dimension style list to assign the variables DIMTXSTY, DIMBLK, DIMBLK1, DIMBLK2, DIMLTYPE, DILTEX1, and DIMLTEX2
            foreach (KeyValuePair<DimensionStyle, string[]> pair in this.dimStyleToHandles)
            {
                DimensionStyle defaultDim = DimensionStyle.Default;

                BlockRecord record;

                record = this.doc.GetObjectByHandle(pair.Value[0]) as BlockRecord;
                pair.Key.DimArrow1 = record != null && this.doc.Blocks.TryGetValue(record.Name, out Block arrow1) ? arrow1 : null;

                record = this.doc.GetObjectByHandle(pair.Value[1]) as BlockRecord;
                pair.Key.DimArrow2 = record != null && this.doc.Blocks.TryGetValue(record.Name, out Block arrow2) ? arrow2 : null;

                record = this.doc.GetObjectByHandle(pair.Value[2]) as BlockRecord;
                pair.Key.LeaderArrow = record != null && this.doc.Blocks.TryGetValue(record.Name, out Block leaderArrow) ? leaderArrow : null;

                TextStyle txtStyle;

                txtStyle = this.doc.GetObjectByHandle(pair.Value[3]) as TextStyle;
                pair.Key.TextStyle = txtStyle == null ? this.GetTextStyle(defaultDim.TextStyle.Name) : this.GetTextStyle(txtStyle.Name);

                Linetype ltype;

                ltype = this.doc.GetObjectByHandle(pair.Value[4]) as Linetype;
                pair.Key.DimLineLinetype = ltype == null ? this.GetLinetype(defaultDim.DimLineLinetype.Name) : this.GetLinetype(ltype.Name);

                ltype = this.doc.GetObjectByHandle(pair.Value[5]) as Linetype;
                pair.Key.ExtLine1Linetype = ltype == null ? this.GetLinetype(defaultDim.ExtLine1Linetype.Name) : this.GetLinetype(ltype.Name);

                ltype = this.doc.GetObjectByHandle(pair.Value[6]) as Linetype;
                pair.Key.ExtLine2Linetype = ltype == null ? this.GetLinetype(defaultDim.ExtLine2Linetype.Name) : this.GetLinetype(ltype.Name);
            }

            HashSet<EntityObject> orphanedEntities = null;

            // post process the image list to assign their image definitions.
            foreach (KeyValuePair<Image, string> pair in this.imgToImgDefHandles)
            {
                Image image = pair.Key;

                if (string.IsNullOrEmpty(pair.Value) || !this.imgDefHandles.TryGetValue(pair.Value, out ImageDefinition imgDef))
                {
                    if (orphanedEntities == null) orphanedEntities = new HashSet<EntityObject>();
                    orphanedEntities.Add(image);
                    continue;
                }

                image.Definition = imgDef;

                // we still need to set the definitive image size, now that we know all units involved
                double factor = UnitHelper.ConversionFactor(this.doc.DrawingVariables.InsUnits, this.doc.RasterVariables.Units);
                image.Width *= factor;
                image.Height *= factor;
            }

            // post process the underlay definition list to assign their image definitions.
            foreach (KeyValuePair<Underlay, string> pair in this.underlayToDefinitionHandles)
            {
                Underlay underlay = pair.Key;
                if (string.IsNullOrEmpty(pair.Value) || !this.underlayDefHandles.TryGetValue(pair.Value, out UnderlayDefinition underlayDef))
                {
                    if (orphanedEntities == null) orphanedEntities = new HashSet<EntityObject>();
                    orphanedEntities.Add(underlay);
                    continue;
                }
                underlay.Definition = underlayDef;
            }

            // post process the MLines to assign their MLineStyle
            foreach (KeyValuePair<MLine, string> pair in this.mLineToStyleNames)
            {
                MLine mline = pair.Key;
                MLineStyle resolvedStyle = null;
                if (!string.IsNullOrEmpty(pair.Value) && this.doc.MlineStyles.TryGetValue(pair.Value, out MLineStyle byName))
                {
                    resolvedStyle = byName;
                }
                else if (this.mLineToStyleHandles.TryGetValue(mline, out string styleHandle) &&
                         this.doc.GetObjectByHandle(styleHandle) is MLineStyle byHandle)
                {
                    resolvedStyle = byHandle;
                }
                mline.Style = resolvedStyle ?? this.GetMLineStyle(pair.Value);
            }

            // post process the entities of the blocks
            foreach (KeyValuePair<Block, List<EntityObject>> pair in this.blockEntities)
            {
                Block block = pair.Key;
                foreach (EntityObject entity in pair.Value)
                {
                    if (orphanedEntities != null && orphanedEntities.Contains(entity))
                    {
                        continue;
                    }
                    // now that we have all information required by the block entities we can add them to the document
                    // entities like MLine and Image require information that is defined AFTER the block section,
                    // this is the case of the MLineStyle and ImageDefinition that are described in the objects section
                    block.Entities.Add(entity);
                }
            }

            // add the DXF entities to the document
            foreach (KeyValuePair<DxfObject, string> pair in this.entityList)
            {
                if (orphanedEntities != null && pair.Key is EntityObject orphaned && orphanedEntities.Contains(orphaned))
                {
                    continue;
                }
                Layout layout;
                Block block;
                if (pair.Value == null)
                {
                    // the Model layout is the default in case the entity has not one defined
                    layout = this.doc.Layouts[Layout.ModelSpaceName];
                    block = layout.AssociatedBlock;
                }
                else if (this.doc.GetObjectByHandle(pair.Value) is BlockRecord ownerRecord)
                {
                    block = this.GetBlock(ownerRecord.Name);
                    layout = block?.Record.Layout ?? this.doc.Layouts[Layout.ModelSpaceName];
                    if (block == null)
                    {
                        block = layout.AssociatedBlock;
                    }
                }
                else
                {
                    layout = this.doc.Layouts[Layout.ModelSpaceName];
                    block = layout.AssociatedBlock;
                }

                // the viewport with id 1 is stored directly in the layout since it has no graphical representation
                if (pair.Key is Viewport viewport)
                {
                    if (viewport.Id == 1)
                    {
                        // the base layout viewport has always id = 1 and we will not add it to the entities list of the document.
                        // this viewport has no graphical representation, it is the view of the paper space layout itself and it does not show the model.
                        layout.Viewport = viewport;
                        layout.Viewport.Owner = block;
                    }
                    else
                    {
                        this.doc.Blocks[layout.AssociatedBlock.Name].Entities.Add(viewport);
                    }
                }
                else
                {
                    // apply the units scale to the insertion scale (this is for not nested blocks)
                    if (pair.Key is Insert insert)
                    {
                        double scale = UnitHelper.ConversionFactor(this.doc.DrawingVariables.InsUnits, insert.Block.Record.Units);
                        insert.RestoreScale(insert.Scale * scale);
                    }

                    if (pair.Key is AttributeDefinition attDef)
                    {
                        if (!layout.AssociatedBlock.AttributeDefinitions.ContainsTag(attDef.Tag))
                        {
                            layout.AssociatedBlock.AttributeDefinitions.Add(attDef);
                        }
                    }

                    if (pair.Key is EntityObject entity)
                    {
                        layout.AssociatedBlock.Entities.Add(entity);
                    }
                }
            }

            // assign a handle to the default layout viewports in case there was no layout viewport with ID=1 in the DXF
            foreach (Layout layout in this.doc.Layouts)
            {
                if (layout.Viewport == null)
                {
                    continue;
                }

                if (string.IsNullOrEmpty(layout.Viewport.Handle))
                {
                    this.doc.NumHandles = layout.Viewport.AssignHandle(this.doc.NumHandles);
                }
            }
            // After loading a DXF the layouts associated blocks will be renamed to strictly follow *Paper_Space, *Paper_Space0, *Paper_Space1,... 
            this.doc.Layouts.RenameAssociatedBlocks();
            
            // post process viewports clipping boundaries
            foreach (KeyValuePair<Viewport, string> pair in this.viewports)
            {
                if (this.doc.GetObjectByHandle(pair.Value) is EntityObject entity)
                {
                    pair.Key.RestoreClippingBoundary(entity);
                }
            }

            // post process the hatch boundary paths
            foreach (KeyValuePair<Hatch, List<HatchBoundaryPath>> pair in this.hatchToPaths)
            {
                Hatch hatch = pair.Key;
                // These paths are the geometry read with this cache, not user edits.
                // Keep the already validated private payload while hydration invokes
                // the same topology/association handlers used by public mutations.
                byte[] originalProxy = hatch.CommonData.ProxyGraphics;
                foreach (HatchBoundaryPath path in pair.Value)
                {
                    List<string> entities = this.hatchContours[path];
                    foreach (string handle in entities)
                    {
                        if (!hatch.Associative)
                            throw new InvalidDataException("HATCH " + hatch.Handle + " has source boundary objects on a non-associative path; this typed combination is not supported.");
                        EntityObject entity = this.GetObjectBySourceHandle(handle) as EntityObject;
                        if (entity == null || ReferenceEquals(entity, hatch) || !ReferenceEquals(hatch.Owner, entity.Owner))
                            throw new InvalidDataException("HATCH " + hatch.Handle + " source boundary reference " + handle + " must identify a retained source entity in the same block.");
                        path.AddContour(entity);
                    }
                    hatch.BoundaryPaths.Add(path);
                }
                hatch.CommonData.ProxyGraphics = originalProxy;
            }

            // post process group entities
            foreach (KeyValuePair<Group, List<string>> pair in this.groupEntities)
            {
                foreach (string handle in pair.Value)
                {
                    if (this.doc.GetObjectByHandle(handle) is EntityObject entity)
                    {
                        pair.Key.Entities.Add(entity);
                    }
                }
            }

            // post process dimension style overrides,
            // it is stored in the dimension XData and the information stored there might contain handles to Linetypes, TextStyles and/or Blocks,
            // Resolve every block/layout, not only the active-layout shortcut. Snapshot each
            // family before callbacks can register referenced table objects or blocks.
            foreach (Dimension dim in this.doc.Blocks.SelectMany(block => block.Entities).OfType<Dimension>().ToArray())
            {
                if (dim.XData.TryGetValue(ApplicationRegistry.DefaultName, out XData xDataOverrides))
                {
                    dim.StyleOverrides.AddOrReplaceRange(this.ReadDimensionStyleOverrideXData(xDataOverrides, dim.Style));
                }
            }
            foreach (Leader leader in this.doc.Blocks.SelectMany(block => block.Entities).OfType<Leader>().ToArray())
            {
                if (leader.XData.TryGetValue(ApplicationRegistry.DefaultName, out XData xDataOverrides))
                {
                    leader.StyleOverrides.AddOrReplaceRange(this.ReadDimensionStyleOverrideXData(xDataOverrides, leader.Style));
                }
            }

            // post process leader annotations
            foreach (KeyValuePair<Leader, string> pair in this.leaderAnnotation)
            {
                if (this.doc.GetObjectByHandle(pair.Value) is EntityObject entity &&
                    (entity.Type == EntityType.MText ||
                     entity.Type == EntityType.Text ||
                     entity.Type == EntityType.Insert ||
                     entity.Type == EntityType.Tolerance))
                {
                    pair.Key.Annotation = entity;
                    //pair.Key.Update(true);
                }
            }

            // post process viewport frozen layers
            foreach (KeyValuePair<Viewport, List<Layer>> pair in this.viewportFrozenLayers)
            {
                foreach (Layer layer in pair.Value)
                {
                    if (layer == null)
                    {
                        continue;
                    }
                    if(pair.Key.FrozenLayers.Contains(layer))
                    {
                       continue; 
                    }
                    pair.Key.FrozenLayers.Add(layer);
                }
            }
        }

        private void BuildLayerStateManager()
        {
            if (string.IsNullOrEmpty(this.layerStateManagerDictionaryHandle))
            {
                return;
            }

            if (!this.dictionaries.TryGetValue(this.layerStateManagerDictionaryHandle, out DictionaryObject lsMangerDictionary))
            {
                return;
            }

            if (lsMangerDictionary.Entries.Count == 0)
            {
                return;
            }

            DictionaryObject lsDictionary = null;
            foreach (KeyValuePair<string, string> entry in lsMangerDictionary.Entries)
            {
                if (string.Equals(entry.Value, DxfObjectCode.LayerStates, StringComparison.OrdinalIgnoreCase))
                {
                    if (this.dictionaries.TryGetValue(entry.Key, out DictionaryObject matched))
                    {
                        lsDictionary = matched;
                    }
                }
            }

            if (lsDictionary == null)
            {
                foreach (string key in lsMangerDictionary.Entries.Keys)
                {
                    if (this.dictionaries.TryGetValue(key, out DictionaryObject fallback))
                    {
                        lsDictionary = fallback;
                        break;
                    }
                }
            }

            if (lsDictionary == null)
            {
                return;
            }

            foreach (KeyValuePair<string, string> entry in lsDictionary.Entries)
            {
                if (!this.xRecords.TryGetValue(entry.Key, out XRecord ls))
                {
                    continue;
                }

                LayerState layerState = new LayerState(entry.Value);
                this.doc.Layers.StateManager.Add(layerState);

                using (IEnumerator<XRecordEntry> enumerator = ls.Entries.GetEnumerator())
                {
                    enumerator.MoveNext();

                    while (enumerator.Current != null)
                    {
                        XRecordEntry recordEntry = enumerator.Current;

                        LayerStateProperties properties;
                        switch (recordEntry.Code)
                        {
                            case 91:
                                layerState.RestoreMask = (LayerStateRestoreMask)(int)recordEntry.Value;
                                enumerator.MoveNext();
                                break;
                            case 301:
                                layerState.Description = this.DecodeEncodedNonAsciiCharacters((string) recordEntry.Value);
                                enumerator.MoveNext();
                                break;
                            case 302:
                                string currentLayerName = this.DecodeEncodedNonAsciiCharacters((string) recordEntry.Value);
                                if (this.doc.Layers.Contains(currentLayerName))
                                {
                                    layerState.CurrentLayer = currentLayerName;
                                }

                                enumerator.MoveNext();
                                break;
                            case 290:
                                layerState.PaperSpace = (bool) recordEntry.Value;
                                enumerator.MoveNext();
                                break;
                            case 330:
                                DxfObject o = this.doc.GetObjectByHandle((string) recordEntry.Value);
                                if (o is Layer layer)
                                {
                                    properties = this.ReadLayerStateProperties(layer.Name, enumerator);
                                    // if the linetype does not exist in the document, the default will be assigned
                                    if (!this.doc.Linetypes.Contains(properties.LinetypeName))
                                    {
                                        properties.LinetypeName = Linetype.DefaultName;
                                    }

                                    if (!layerState.Properties.ContainsKey(properties.Name))
                                    {
                                        layerState.Properties.Add(properties.Name, properties);
                                    }
                                }
                                else
                                {
                                    enumerator.MoveNext();
                                }

                                break;
                            case 8:
                                properties = this.ReadLayerStateProperties(this.DecodeEncodedNonAsciiCharacters((string) recordEntry.Value), enumerator);
                                // only layer properties that exist in the actual document will be added
                                if (this.doc.Layers.Contains(properties.Name))
                                {
                                    // if the linetype does not exist in the document, the default will be assigned
                                    if (!this.doc.Linetypes.Contains(properties.LinetypeName))
                                    {
                                        properties.LinetypeName = Linetype.DefaultName;
                                    }
                                    
                                    if (!layerState.Properties.ContainsKey(properties.Name))
                                    {
                                        layerState.Properties.Add(properties.Name, properties);
                                    }
                                }
                                break;
                            default:
                                enumerator.MoveNext();
                                break;
                        }
                    }
                }
            }
        }

        private LayerStateProperties ReadLayerStateProperties(string name, IEnumerator<XRecordEntry> enumerator)
        {
            LayerPropertiesFlags flags = LayerPropertiesFlags.Plot;
            string lineTypeName = Linetype.DefaultName;
            //string plotStyle = string.Empty;
            AciColor color = AciColor.Default;
            Lineweight lineweight = Lineweight.Default;
            Transparency transparency = new Transparency(0);

            while (enumerator.MoveNext())
            {
                if (enumerator.Current == null)
                {
                    break;
                }

                XRecordEntry recordEntry = enumerator.Current;
                if (recordEntry.Code == 8 || recordEntry.Code == 330)
                {
                    break;
                }

                switch (recordEntry.Code)
                {
                    case 90:
                        flags = (LayerPropertiesFlags) (int) recordEntry.Value;
                        break;
                    case 62:
                        if (!color.UseTrueColor)
                        {
                            color = SafeAciColorFromCadIndex((short) recordEntry.Value, AciColor.Default);
                        }
                        break;
                    case 370:
                        lineweight = (Lineweight) (short) recordEntry.Value;
                        break;
                    case 331:
                        Linetype linetype = this.doc.GetObjectByHandle((string) recordEntry.Value) as Linetype;
                        lineTypeName = linetype == null ? Linetype.DefaultName : linetype.Name;
                        break;
                    case 6:
                        // bad decision of storing the same information in two different codes (6 and 331)
                        // if there is a discrepancy between the values which one should be chosen?
                        lineTypeName = this.DecodeEncodedNonAsciiCharacters((string) recordEntry.Value);
                        break;
                    case 1:
                        //plotStyle = (string) recordEntry.Value;
                        break;
                    case 440:
                        int alpha = (int) recordEntry.Value;
                        transparency = Transparency.FromLayerStateAlphaValue(alpha);
                        break;
                    case 92:
                        color = AciColor.FromTrueColor((int) recordEntry.Value);
                        break;
                }
            }

            return new LayerStateProperties(name)
            {
                Flags = flags,
                Color = color,
                Lineweight = lineweight,
                LinetypeName = lineTypeName,
                //PlotStyleName = plotStyle,
                Transparency = transparency
            };
        }

        private void RelinkOrphanLayouts()
        {
            // add any additional layouts corresponding to the PaperSpace block records not referenced by any layout
            // these are fixes for possible errors with layouts and their associated blocks. This should never happen.
            foreach (BlockRecord r in this.blockRecordPointerToLayout.Values)
            {
                Layout layout = null;

                // the *ModelSpace block must be linked to a layout called "Model"
                if (string.Equals(r.Name, Block.DefaultModelSpaceName, StringComparison.OrdinalIgnoreCase))
                {
                    foreach (Layout l in this.orphanLayouts)
                    {
                        if (string.Equals(l.Name, Layout.ModelSpaceName, StringComparison.OrdinalIgnoreCase))
                        {
                            layout = l;
                            break;
                        }
                    }

                    if (layout == null)
                    {
                        // we will create a "Model" layout since we haven't found any
                        layout = Layout.ModelSpace;
                        this.doc.Layouts.Add(layout);
                        continue;
                    }
                    // we have a suitable layout
                    layout.AssociatedBlock = this.GetBlock(r.Name);
                    this.orphanLayouts.Remove(layout);
                    this.doc.Layouts.Add(layout);
                    continue;
                }

                // the *PaperSpace block cannot be linked with a layout called "Model"
                // check if we have any orphan layouts
                if (this.orphanLayouts.Count > 0)
                {
                    foreach (Layout l in this.orphanLayouts)
                    {
                        // find the first occurrence of a layout not named "Model"
                        if (!string.Equals(l.Name, Layout.ModelSpaceName, StringComparison.OrdinalIgnoreCase))
                        {
                            layout = l;
                            break;
                        }
                    }
                    if (layout != null)
                    {
                        // we have a suitable layout
                        layout.AssociatedBlock = this.GetBlock(r.Name);
                        this.doc.Layouts.Add(layout);
                        this.orphanLayouts.Remove(layout);
                        continue;
                    }
                }

                // create a new Layout in case there are now more suitable orphans
                short counter = 1;
                string layoutName = "Layout" + 1;

                while (this.doc.Layouts.Contains(layoutName))
                {
                    counter += 1;
                    layoutName = "Layout" + counter;
                }
                layout = new Layout(layoutName)
                {
                    TabOrder = (short) (this.doc.Layouts.Count + 1),
                    AssociatedBlock = this.GetBlock(r.Name)
                };

                this.doc.Layouts.Add(layout);
            }

            // if there are still orphan layouts add them to the list, it will create an associate block for them
            foreach (Layout orphan in this.orphanLayouts)
            {
                this.doc.Layouts.Add(orphan, false);
            }

            // add ModelSpace layout if it does not exist
            this.doc.Layouts.Add(Layout.ModelSpace);
        }

        private double ResolveTextHeight(double height, TextStyle style)
        {
            if (height > 0.0 && !double.IsInfinity(height))
            {
                return height;
            }
            if (style != null && style.Height > 0.0 && !double.IsInfinity(style.Height))
            {
                return style.Height;
            }
            return this.doc.DrawingVariables.TextSize > 0.0 ? this.doc.DrawingVariables.TextSize : 2.5;
        }

        private string ReadExtensionDictionaryGroup()
        {
            string handle = string.Empty;
            //string dictionaryGroup = this.chunk.ReadString().Remove(0, 1);

            this.chunk.Next();
            
            while (this.chunk.Code != 102 && this.chunk.Code != 0)
            {
                switch (this.chunk.Code)
                {
                    //case 330:
                    //    handle = this.chunk.ReadHex();
                    //    break;
                    case 360:
                        handle = this.chunk.ReadHex();
                        break;
                }
                this.chunk.Next();
            }

            return handle;
        }

        private XData ReadXDataRecord(ApplicationRegistry appReg)
        {
            XData xData = new XData(appReg);
            this.chunk.Next();

            while (this.chunk.Code >= 1000 && this.chunk.Code <= 1071)
            {
                if (this.chunk.Code == (short) XDataCode.AppReg)
                    break;

                XDataCode code = (XDataCode) this.chunk.Code;
                object value = null;
                switch (code)
                {
                    case XDataCode.String:
                        value = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        break;
                    case XDataCode.AppReg:
                        // Application name cannot appear inside the extended data, AutoCAD assumes it is the beginning of a new application extended data group
                        break;
                    case XDataCode.ControlString:
                        value = this.chunk.ReadString();
                        break;
                    case XDataCode.LayerName:
                        value = this.DecodeEncodedNonAsciiCharacters(this.chunk.ReadString());
                        break;
                    case XDataCode.BinaryData:
                        value = this.chunk.ReadBytes();
                        break;
                    case XDataCode.DatabaseHandle:
                        value = this.chunk.ReadString();
                        break;
                    case XDataCode.RealX:
                    case XDataCode.RealY:
                    case XDataCode.RealZ:
                    case XDataCode.WorldSpacePositionX:
                    case XDataCode.WorldSpacePositionY:
                    case XDataCode.WorldSpacePositionZ:
                    case XDataCode.WorldSpaceDisplacementX:
                    case XDataCode.WorldSpaceDisplacementY:
                    case XDataCode.WorldSpaceDisplacementZ:
                    case XDataCode.WorldDirectionX:
                    case XDataCode.WorldDirectionY:
                    case XDataCode.WorldDirectionZ:
                    case XDataCode.Real:
                    case XDataCode.Distance:
                    case XDataCode.ScaleFactor:
                        value = this.chunk.ReadDouble();
                        break;
                    case XDataCode.Int16:
                        value = this.chunk.ReadShort();
                        break;
                    case XDataCode.Int32:
                        value = this.chunk.ReadInt();
                        break;
                }

                if (value != null)
                {
                    try
                    {
                        XDataRecord xDataRecord = new XDataRecord(code, value);
                        xData.XDataRecord.Add(xDataRecord);
                    }
                    catch (ArgumentException)
                    {
                        // Skip malformed XData record payloads (e.g. oversized strings/binary chunks or non-hex handles).
                    }
                }
                this.chunk.Next();
            }

            return xData;
        }

        private string DecodeEncodedNonAsciiCharacters(string text)
        {
            if (string.IsNullOrEmpty(text))
            {
                return text;
            }

            if (this.decodedStrings.TryGetValue(text, out string decoded))
            {
                return decoded;
            }

            int length = text.Length;
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < length; i++)
            {
                char c = text[i];
                if (c == '\\')
                {
                    if (DxfCodePageHelper.TryDecodeMifEscape(text, i, out string mifDecoded))
                    {
                        sb.Append(mifDecoded);
                        i += 7;
                        continue;
                    }
                    if (i + 6 < length)
                    {
                        // \U+#### where #### is a four digits hexadecimal number
                        if ((text[i + 1] == 'U' || text[i + 1] == 'u') && text[i + 2] == '+')
                        {
                            string hex = text.Substring(i + 3, 4);
                            if (int.TryParse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out int value))
                            {
                                c = (char) value;
                                i += 6;
                            }
                        }
                    }
                }
                sb.Append(c);
            }
            decoded = sb.ToString();

            // decoding of encoded non ASCII characters using regular expressions,
            // this code is slower depends on the number of non ASCII characters in the string
            //decoded = Regex.Replace(
            //    text,
            //    @"\\U\+(?<hex>[a-zA-Z0-9]{4})",
            //    m => ((char)int.Parse(m.Groups["hex"].Value, NumberStyles.HexNumber)).ToString(CultureInfo.InvariantCulture), RegexOptions.IgnoreCase);

            this.decodedStrings.Add(text, decoded);
            return decoded;
        }

        private void CheckDimBlockName(string name)
        {
            // the AutoCad block names has the form *D#
            // we need to find which is the last available number, in case more dimensions are added
            if (!name.StartsWith("*D", StringComparison.OrdinalIgnoreCase))
            {
                return;
            }

            string token = name.Remove(0, 2);
            if (!int.TryParse(token, out int num))
            {
                return;
            }

            if (num > this.doc.DimensionBlocksIndex)
            {
                this.doc.DimensionBlocksIndex = num;
            }
        }

        private void CheckGroupName(string name)
        {
            // the AutoCad group names has the form *A#
            // we need to find which is the last available number, in case more groups are added
            if (!name.StartsWith("*A", StringComparison.OrdinalIgnoreCase))
            {
                return;
            }

            string token = name.Remove(0, 2);
            if (!int.TryParse(token, out int num))
            {
                return;
            }

            if (num > this.doc.GroupNamesIndex)
            {
                this.doc.GroupNamesIndex = num;
            }
        }

        private static TextAlignment ObtainAlignment(short horizontal, short vertical)
        {
            TextAlignment alignment = TextAlignment.BaselineLeft;

            if (horizontal == 0 && vertical == 3)
            {
                alignment = TextAlignment.TopLeft;
            }
            else if (horizontal == 1 && vertical == 3)
            {
                alignment = TextAlignment.TopCenter;
            }
            else if (horizontal == 2 && vertical == 3)
            {
                alignment = TextAlignment.TopRight;
            }
            else if (horizontal == 0 && vertical == 2)
            {
                alignment = TextAlignment.MiddleLeft;
            }
            else if (horizontal == 1 && vertical == 2)
            {
                alignment = TextAlignment.MiddleCenter;
            }
            else if (horizontal == 2 && vertical == 2)
            {
                alignment = TextAlignment.MiddleRight;
            }
            else if (horizontal == 0 && vertical == 1)
            {
                alignment = TextAlignment.BottomLeft;
            }
            else if (horizontal == 1 && vertical == 1)
            {
                alignment = TextAlignment.BottomCenter;
            }
            else if (horizontal == 2 && vertical == 1)
            {
                alignment = TextAlignment.BottomRight;
            }
            else if (horizontal == 0 && vertical == 0)
            {
                alignment = TextAlignment.BaselineLeft;
            }

            if (horizontal == 1 && vertical == 0)
            {
                alignment = TextAlignment.BaselineCenter;
            }
            else if (horizontal == 2 && vertical == 0)
            {
                alignment = TextAlignment.BaselineRight;
            }
            else if (horizontal == 3 && vertical == 0)
            {
                alignment = TextAlignment.Aligned;
            }
            else if (horizontal == 4 && vertical == 0)
            {
                alignment = TextAlignment.Middle;
            }
            else if (horizontal == 5 && vertical == 0)
            {
                alignment = TextAlignment.Fit;
            }

            return alignment;
        }

        private static AciColor SafeAciColorFromCadIndex(short index, AciColor fallback)
        {
            return index >= 0 && index <= 256 ? AciColor.FromCadIndex(index) : (fallback ?? AciColor.Default);
        }

        private void SkipControlGroup()
        {
            int depth = 1;
            this.chunk.Next();
            while (this.chunk.Code != 0 && depth > 0)
            {
                if (this.chunk.Code == 102)
                {
                    string marker = this.chunk.ReadString();
                    if (marker.StartsWith("{", StringComparison.Ordinal))
                    {
                        depth++;
                    }
                    else if (marker == "}")
                    {
                        depth--;
                    }
                }
                this.chunk.Next();
            }
        }

        private static ApplicationRegistry CreateApplicationRegistry(string name)
        {
            return TableObject.IsValidName(name) ? new ApplicationRegistry(name) : ApplicationRegistry.Default;
        }

        private ApplicationRegistry GetApplicationRegistry(string name)
        {
            if (!TableObject.IsValidName(name))
            {
                name = ApplicationRegistry.DefaultName;
            }

            if (this.doc.ApplicationRegistries == null)
            {
                this.AdvanceSyntheticHandleSeed();
                this.doc.ApplicationRegistries = new ApplicationRegistries(this.doc);
            }

            if (this.doc.ApplicationRegistries.TryGetValue(name, out ApplicationRegistry appReg))
            {
                return appReg;
            }

            // if an entity references a table object not defined in the tables section a new one will be created
            this.AdvanceSyntheticHandleSeed();
            return this.doc.ApplicationRegistries.Add(new ApplicationRegistry(name));
        }

        private Block GetBlock(string name)
        {
            if (string.IsNullOrEmpty(name))
            {
                return null;
            }

            if (this.doc.Blocks.TryGetValue(name, out Block block))
            {
                return block;
            }

            if (name.StartsWith("*", StringComparison.Ordinal))
            {
                this.AdvanceSyntheticHandleSeed();
                return this.doc.Blocks.Add(new Block(name, null, null, false));
            }

            if (!TableObject.IsValidName(name))
            {
                return null;
            }

            this.AdvanceSyntheticHandleSeed();
            return this.doc.Blocks.Add(new Block(name));
        }

        private Layer GetLayer(string name)
        {
            // invalid names or that are defined in external drawings will be given the default
            if (!TableObject.IsValidName(name))
            {
                name = Layer.DefaultName;
            }

            if (this.doc.Layers.TryGetValue(name, out Layer layer))
            {
                return layer;
            }

            // if an entity references a table object not defined in the tables section a new one will be created
            this.AdvanceSyntheticHandleSeed();
            return this.doc.Layers.Add(new Layer(name));
        }

        private Linetype GetLinetype(string name)
        {
            // invalid names or that are defined in external drawings will be given the default
            if (!TableObject.IsValidName(name))
            {
                name = Linetype.DefaultName;
            }

            if (this.doc.Linetypes == null)
            {
                this.AdvanceSyntheticHandleSeed();
                this.doc.Linetypes = new Linetypes(this.doc);
            }

            if (this.doc.Linetypes.TryGetValue(name, out Linetype linetype))
            {
                return linetype;
            }
            else
            {
                foreach (Linetype complexLinetype in this.complexLinetypes)
                {
                    if (string.Equals(name, complexLinetype.Name, StringComparison.InvariantCultureIgnoreCase))
                    {
                        return complexLinetype;
                    }
                }
            }
            // if an entity references a table object not defined in the tables section a new one will be created
            this.AdvanceSyntheticHandleSeed();
            return this.doc.Linetypes.Add(new Linetype(name));
        }

        private TextStyle GetTextStyle(string name)
        {
            // invalid names or that are defined in external drawings will be given the default
            if (!TableObject.IsValidName(name))
            {
                name = TextStyle.DefaultName;
            }

            if (this.doc.TextStyles.TryGetValue(name, out TextStyle style))
            {
                return style;
            }

            // if an entity references a table object not defined in the tables section a new one will be created
            this.AdvanceSyntheticHandleSeed();
            return this.doc.TextStyles.Add(new TextStyle(name, TextStyle.DefaultFont));
        }

        private DimensionStyle GetDimensionStyle(string name)
        {
            // invalid names or that are defined in external drawings will be given the default
            if (!TableObject.IsValidName(name))
            {
                name = DimensionStyle.DefaultName;
            }

            if (this.doc.DimensionStyles.TryGetValue(name, out DimensionStyle style))
            {
                return style;
            }

            // if an entity references a table object not defined in the tables section a new one will be created
            this.AdvanceSyntheticHandleSeed();
            return this.doc.DimensionStyles.Add(new DimensionStyle(name));
        }

        private MLineStyle GetMLineStyle(string name)
        {
            // invalid names or that are defined in external drawings will be given the default
            if (!TableObject.IsValidName(name))
            {
                name = MLineStyle.DefaultName;
            }

            if (this.doc.MlineStyles.TryGetValue(name, out MLineStyle style))
            {
                return style;
            }

            this.AdvanceSyntheticHandleSeed();
            return this.doc.MlineStyles.Add(new MLineStyle(name));
        }

        #endregion
    }
}
