using System;

namespace netDxf.Tables
{
    public partial class DimensionStyle
    {
        private double tickSize;
        private double textVerticalPosition;
        private double? jogAngle;
        private int? arcLengthSymbol;
        private short? storedDimUnit;
        private short? storedDimFit;

        /// <summary>Gets or sets the stored oblique stroke size (DIMTSZ). Zero selects arrowheads; positive values select strokes. The default is zero.</summary>
        /// <remarks>This setting is retained in DXF. Dimension block generation does not implement every dimension style setting.</remarks>
        public double TickSize
        {
            get { return this.tickSize; }
            set { ValidateStoredDimensionReal(value, true, nameof(value)); this.tickSize = value; }
        }

        /// <summary>Gets or sets the stored vertical text offset as a multiple of text height (DIMTVP). The default is zero.</summary>
        /// <remarks>This finite signed value applies when DIMTAD is zero. It is stored independently of TextVerticalPlacement.</remarks>
        public double TextVerticalPosition
        {
            get { return this.textVerticalPosition; }
            set { ValidateStoredDimensionReal(value, false, nameof(value)); this.textVerticalPosition = value; }
        }

        /// <summary>Gets or sets the stored user positioned text flag (DIMUPT). The default is false.</summary>
        /// <remarks>This setting controls interactive dimension placement in CAD applications. It does not change an entity's manually positioned text flag.</remarks>
        public bool UserPositionedText { get; set; }

        /// <summary>Gets or sets the optional jog angle in radians for jogged radius dimensions (DIMJOGANG, group code 50, R2007+).</summary>
        public double? JogAngle
        {
            get { return this.jogAngle; }
            set
            {
                if (value.HasValue) ValidateStoredDimensionReal(value.Value, false, nameof(value));
                this.jogAngle = value;
            }
        }

        /// <summary>Gets or sets the optional arc length symbol display mode (DIMARCSYM, group code 90, R2007+).</summary>
        public int? ArcLengthSymbol
        {
            get { return this.arcLengthSymbol; }
            set { this.arcLengthSymbol = value; }
        }

        /// <summary>Gets or sets the optional legacy stored unit format (DIMUNIT, group code 270).</summary>
        public short? StoredDimUnit
        {
            get { return this.storedDimUnit; }
            set { this.storedDimUnit = value; }
        }

        /// <summary>Gets or sets the optional legacy stored fit option (DIMFIT, group code 287).</summary>
        public short? StoredDimFit
        {
            get { return this.storedDimFit; }
            set { this.storedDimFit = value; }
        }

        internal static void ValidateStoredDimensionReal(double value, bool nonnegative, string parameter)
        {
            if (double.IsNaN(value) || double.IsInfinity(value) || (nonnegative && value < 0))
                throw new ArgumentOutOfRangeException(parameter, value, nonnegative ? "The value must be finite and nonnegative." : "The value must be finite.");
        }
    }
}
