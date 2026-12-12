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
using System.Collections.ObjectModel;
using netDxf.Collections;

namespace netDxf.Tables
{
    /// <summary>
    /// Represents a User Coordinate System.
    /// </summary>
    public partial class UCS :
        TableObject
    {
        #region private fields

        private Vector3 origin;
        private Vector3 xAxis;
        private Vector3 yAxis;
        private Vector3 zAxis;
        private double elevation;
        private readonly Dictionary<UcsOrthographicType, Vector3> orthographicOrigins = new Dictionary<UcsOrthographicType, Vector3>();
        private readonly ReadOnlyDictionary<UcsOrthographicType, Vector3> readOnlyOrthographicOrigins;

        #endregion

        #region constructors

        /// <summary>
        /// Initializes a new instance of the <c>UCS</c> class.
        /// </summary>
        /// <param name="name">User coordinate system name.</param>
        public UCS(string name)
            : this(name, true)
        {
        }

        internal UCS(string name, bool checkName)
            : base(name, DxfObjectCode.Ucs, checkName)
        {
            if (string.IsNullOrEmpty(name))
            {
                throw new ArgumentNullException(nameof(name), "The UCS name should be at least one character long.");
            }

            this.readOnlyOrthographicOrigins = new ReadOnlyDictionary<UcsOrthographicType, Vector3>(this.orthographicOrigins);
            this.origin = Vector3.Zero;
            this.xAxis = Vector3.UnitX;
            this.yAxis = Vector3.UnitY;
            this.zAxis = Vector3.UnitZ;
        }

        /// <summary>
        /// Initializes a new instance of the <c>UCS</c> class.
        /// </summary>
        /// <param name="name">User coordinate system name.</param>
        /// <param name="origin">Origin in WCS.</param>
        /// <param name="xDirection">X-axis direction in WCS.</param>
        /// <param name="yDirection">Y-axis direction in WCS.</param>
        /// <remarks>
        /// The x-axis direction and y-axis direction must be perpendicular.
        /// </remarks>
        public UCS(string name, Vector3 origin, Vector3 xDirection, Vector3 yDirection)
            : this(name, origin, xDirection, yDirection, true)
        {
        }

        internal UCS(string name, Vector3 origin, Vector3 xDirection, Vector3 yDirection, bool checkName)
            : base(name, DxfObjectCode.Ucs, checkName)
        {
            if (Vector3.Equals(Vector3.Zero, xDirection, 0.0) ||
                Vector3.Equals(Vector3.Zero, yDirection, 0.0) ||
                !Vector3.ArePerpendicular(xDirection, yDirection))
            {
                throw new ArgumentException("X-axis direction and Y-axis direction must be non-zero and perpendicular.");
            }

            this.readOnlyOrthographicOrigins = new ReadOnlyDictionary<UcsOrthographicType, Vector3>(this.orthographicOrigins);
            this.origin = origin;
            this.xAxis = xDirection;
            this.xAxis.Normalize();
            this.yAxis = yDirection;
            this.yAxis.Normalize();
            this.zAxis = Vector3.CrossProduct(this.xAxis, this.yAxis);
        }

        #endregion

        #region public properties

        /// <summary>
        /// Gets or sets the user coordinate system origin in WCS.
        /// </summary>
        public Vector3 Origin
        {
            get { return this.origin; }
            set { this.origin = value; }
        }

        /// <summary>
        /// Gets or sets the elevation associated with this user coordinate system.
        /// </summary>
        /// <remarks>
        /// This is the UCS table record elevation (DXF group code 146), in drawing units.
        /// It is independent of the origin and does not modify coordinate transformations.
        /// The default value is zero.
        /// </remarks>
        public double Elevation
        {
            get { return this.elevation; }
            set
            {
                if (double.IsNaN(value) || double.IsInfinity(value))
                {
                    throw new ArgumentOutOfRangeException(nameof(value), value, "The UCS elevation must be finite.");
                }
                this.elevation = value;
            }
        }

        /// <summary>
        /// Gets a read-only view of the explicitly stored orthographic origin overrides.
        /// </summary>
        /// <remarks>
        /// These are the DXF group 71 and 13/23/33 pairs, in the coordinate representation
        /// of the UCS record. An absent override is distinct from an explicit zero point.
        /// Use SetOrthographicOrigin and RemoveOrthographicOrigin to change this collection.
        /// No coordinate transformation is applied when storing or retrieving an override.
        /// </remarks>
        public IReadOnlyDictionary<UcsOrthographicType, Vector3> OrthographicOrigins
        {
            get { return this.readOnlyOrthographicOrigins; }
        }

        /// <summary>
        /// Gets the user coordinate system x-axis direction in WCS.
        /// </summary>
        public Vector3 XAxis
        {
            get { return this.xAxis; }
        }

        /// <summary>
        /// Gets the user coordinate system y-axis direction in WCS.
        /// </summary>
        public Vector3 YAxis
        {
            get { return this.yAxis; }
        }

        /// <summary>
        /// Gets the user coordinate system z-axis direction in WCS.
        /// </summary>
        public Vector3 ZAxis
        {
            get { return this.zAxis; }
        }

        /// <summary>
        /// Gets the owner of the actual user coordinate system.
        /// </summary>
        public new UCSs Owner
        {
            get { return (UCSs) base.Owner; }
            internal set { base.Owner = value; }
        }

        #endregion

        #region public methods

        /// <summary>Sets an origin override for one of the six orthographic UCS types.</summary>
        /// <param name="type">Orthographic type, from Top through Right.</param>
        /// <param name="origin">Finite origin point stored in the UCS record.</param>
        public void SetOrthographicOrigin(UcsOrthographicType type, Vector3 origin)
        {
            ValidateOrthographicType(type);
            if (double.IsNaN(origin.X) || double.IsInfinity(origin.X) ||
                double.IsNaN(origin.Y) || double.IsInfinity(origin.Y) ||
                double.IsNaN(origin.Z) || double.IsInfinity(origin.Z))
            {
                throw new ArgumentOutOfRangeException(nameof(origin), origin, "The orthographic origin must be finite.");
            }
            this.orthographicOrigins[type] = origin;
        }

        /// <summary>Gets an explicitly stored orthographic origin without inventing an override.</summary>
        /// <param name="type">Orthographic type, from Top through Right.</param>
        /// <param name="origin">Stored point, or the zero vector when no override exists.</param>
        /// <returns>True when an explicit origin override exists.</returns>
        public bool TryGetOrthographicOrigin(UcsOrthographicType type, out Vector3 origin)
        {
            ValidateOrthographicType(type);
            return this.orthographicOrigins.TryGetValue(type, out origin);
        }

        /// <summary>Removes an explicit origin override, restoring the DXF default for that type.</summary>
        /// <param name="type">Orthographic type, from Top through Right.</param>
        /// <returns>True if an override was removed.</returns>
        public bool RemoveOrthographicOrigin(UcsOrthographicType type)
        {
            ValidateOrthographicType(type);
            return this.orthographicOrigins.Remove(type);
        }

        private static void ValidateOrthographicType(UcsOrthographicType type)
        {
            if (type < UcsOrthographicType.Top || type > UcsOrthographicType.Right)
            {
                throw new ArgumentOutOfRangeException(nameof(type), type, "The orthographic type must be in the range 1 through 6.");
            }
        }

        /// <summary>
        /// Sets the user coordinate system x-axis and y-axis direction.
        /// </summary>
        /// <param name="xDirection">X-axis direction in WCS.</param>
        /// <param name="yDirection">Y-axis direction in WCS.</param>
        public void SetAxis(Vector3 xDirection, Vector3 yDirection)
        {
            if (Vector3.Equals(Vector3.Zero, xDirection, 0.0) ||
                Vector3.Equals(Vector3.Zero, yDirection, 0.0) ||
                !Vector3.ArePerpendicular(xDirection, yDirection))
            {
                throw new ArgumentException("X-axis direction and Y-axis direction must be non-zero and perpendicular.");
            }
            this.xAxis = xDirection;
            this.xAxis.Normalize();
            this.yAxis = yDirection;
            this.yAxis.Normalize();
            this.zAxis = Vector3.CrossProduct(this.xAxis, this.yAxis);
        }

        /// <summary>
        /// Creates a new user coordinate system from the x-axis and a point on XY plane.
        /// </summary>
        /// <param name="name">User coordinate system name.</param>
        /// <param name="origin">Origin in WCS.</param>
        /// <param name="xDirection">X-axis direction in WCS.</param>
        /// <param name="pointOnPlaneXY">Point on the XY plane.</param>
        /// <returns>A new user coordinate system.</returns>
        public static UCS FromXAxisAndPointOnXYplane(string name, Vector3 origin, Vector3 xDirection, Vector3 pointOnPlaneXY)
        {
            UCS ucs = new UCS(name);
            ucs.origin = origin;
            ucs.xAxis = xDirection;
            ucs.xAxis.Normalize();
            ucs.zAxis = Vector3.CrossProduct(xDirection, pointOnPlaneXY);
            ucs.zAxis.Normalize();
            ucs.yAxis = Vector3.CrossProduct(ucs.zAxis, ucs.xAxis);
            return ucs;
        }

        /// <summary>
        /// Creates a new user coordinate system from the XY plane normal (z-axis).
        /// </summary>
        /// <param name="name">User coordinate system name.</param>
        /// <param name="origin">Origin in WCS.</param>
        /// <param name="normal">XY plane normal (z-axis).</param>
        /// <returns>A new user coordinate system.</returns>
        /// <remarks>This method uses the ArbitraryAxis algorithm to obtain the user coordinate system x-axis and y-axis.</remarks>
        public static UCS FromNormal(string name, Vector3 origin, Vector3 normal)
        {
            Matrix3 mat = MathHelper.ArbitraryAxis(normal);
            UCS ucs = new UCS(name);
            ucs.origin = origin;
            ucs.xAxis = new Vector3(mat.M11, mat.M21, mat.M31);
            ucs.yAxis = new Vector3(mat.M12, mat.M22, mat.M32);
            ucs.zAxis = new Vector3(mat.M13, mat.M23, mat.M33);
            return ucs;
        }

        /// <summary>
        /// Creates a new user coordinate system from the XY plane normal (z-axis).
        /// </summary>
        /// <param name="name">User coordinate system name.</param>
        /// <param name="origin">Origin in WCS.</param>
        /// <param name="normal">XY plane normal (z-axis).</param>
        /// <param name="rotation">The counter-clockwise angle in radians along the normal (z-axis).</param>
        /// <returns>A new user coordinate system.</returns>
        /// <remarks>This method uses the ArbitraryAxis algorithm to obtain the user coordinate system x-axis and y-axis.</remarks>
        public static UCS FromNormal(string name, Vector3 origin, Vector3 normal, double rotation)
        {
            Matrix3 mat = MathHelper.ArbitraryAxis(normal);
            Matrix3 rot = Matrix3.RotationZ(rotation);
            mat *= rot;
            UCS ucs = new UCS(name);
            ucs.origin = origin;
            ucs.xAxis = new Vector3(mat.M11, mat.M21, mat.M31);
            ucs.yAxis = new Vector3(mat.M12, mat.M22, mat.M32);
            ucs.zAxis = new Vector3(mat.M13, mat.M23, mat.M33);
            return ucs;
        }

        /// <summary>
        /// Gets the user coordinate system rotation matrix.
        /// </summary>
        /// <returns>A Matrix3.</returns>
        public Matrix3 GetTransformation()
        {
            return new Matrix3(this.xAxis.X, this.yAxis.X, this.zAxis.X,
                               this.xAxis.Y, this.yAxis.Y, this.zAxis.Y,
                               this.xAxis.Z, this.yAxis.Z, this.zAxis.Z);
        }

        /// <summary>
        /// Transforms a point between coordinate systems.
        /// </summary>
        /// <param name="point">Point to transform.</param>
        /// <param name="from">Points coordinate system.</param>
        /// <param name="to">Coordinate system of the transformed points.</param>
        /// <returns>Transformed point list.</returns>
        public Vector3 Transform(Vector3 point, CoordinateSystem from, CoordinateSystem to)
        {
            Matrix3 transformation = this.GetTransformation();
            Vector3 translation = this.origin;

            switch (from)
            {
                case CoordinateSystem.World when to == CoordinateSystem.Object:
                {
                    transformation = transformation.Transpose();
                    return transformation * (point - translation);
                }
                case CoordinateSystem.Object when to == CoordinateSystem.World:
                {
                    return transformation * point + translation;
                }
                default:
                    return point;
            }
        }

        /// <summary>
        /// Transforms a point list between coordinate systems.
        /// </summary>
        /// <param name="points">Points to transform.</param>
        /// <param name="from">Points coordinate system.</param>
        /// <param name="to">Coordinate system of the transformed points.</param>
        /// <returns>Transformed point list.</returns>
        public List<Vector3> Transform(IEnumerable<Vector3> points, CoordinateSystem from, CoordinateSystem to)
        {
            if (points == null)
            {
                throw new ArgumentNullException(nameof(points));
            }

            Matrix3 transformation = this.GetTransformation();
            Vector3 translation = this.origin;
            List<Vector3> transPoints;

            switch (from)
            {
                case CoordinateSystem.World when to == CoordinateSystem.Object:
                {
                    transPoints = new List<Vector3>();
                    transformation = transformation.Transpose();
                    foreach (Vector3 p in points)
                    {
                        transPoints.Add(transformation * (p - translation));
                    }

                    return transPoints;
                }
                case CoordinateSystem.Object when to == CoordinateSystem.World:
                {
                    transPoints = new List<Vector3>();
                    foreach (Vector3 p in points)
                    {
                        transPoints.Add(transformation * p + translation);
                    }
                    return transPoints;
                }
                default:
                    return new List<Vector3>(points);
            }
        }

        #endregion

        #region overrides

        /// <summary>
        /// Checks if this instance has been referenced by other DxfObjects. 
        /// </summary>
        /// <returns>
        /// Returns true if this instance has been referenced by other DxfObjects, false otherwise.
        /// It will always return false if this instance does not belong to a document.
        /// </returns>
        /// <remarks>
        /// This method returns the same value as the HasReferences method that can be found in the TableObjects class.
        /// </remarks>
        public override bool HasReferences()
        {
            return this.Owner != null && this.Owner.HasReferences(this.Name);
        }

        /// <summary>
        /// Gets the list of DxfObjects referenced by this instance.
        /// </summary>
        /// <returns>
        /// A list of DxfObjectReference that contains the DxfObject referenced by this instance and the number of times it does.
        /// It will return null if this instance does not belong to a document.
        /// </returns>
        /// <remarks>
        /// This method returns the same list as the GetReferences method that can be found in the TableObjects class.
        /// </remarks>
        public override List<DxfObjectReference> GetReferences()
        {
            return this.Owner?.GetReferences(this.Name);
        }

        /// <summary>
        /// Creates a new UCS that is a copy of the current instance.
        /// </summary>
        /// <param name="newName">UCS name of the copy.</param>
        /// <returns>A new UCS that is a copy of this instance.</returns>
        public override TableObject Clone(string newName)
        {
            UCS copy = new UCS(newName)
            {
                Origin = this.origin,
                Elevation = this.elevation,
                Flags = this.Flags,
                xAxis = this.xAxis,
                yAxis = this.yAxis,
                zAxis = this.zAxis,
            };

            this.CopyOrthographicBaseTo(copy);
            foreach (KeyValuePair<UcsOrthographicType, Vector3> pair in this.orthographicOrigins)
            {
                copy.orthographicOrigins.Add(pair.Key, pair.Value);
            }

            foreach (XData data in this.XData.Values)
            {
                copy.XData.Add((XData)data.Clone());
            }

            return copy;
        }

        /// <summary>
        /// Creates a new UCS that is a copy of the current instance.
        /// </summary>
        /// <returns>A new UCS that is a copy of this instance.</returns>
        public override object Clone()
        {
            return this.Clone(this.Name);
        }

        #endregion
    }
}