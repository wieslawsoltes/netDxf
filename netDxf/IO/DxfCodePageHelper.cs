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
using System.Globalization;
using System.Reflection;
using System.Text;

namespace netDxf.IO
{
    internal static class DxfCodePageHelper
    {
        private static volatile bool providerRegistered;

        private static readonly Dictionary<string, int> NamedCodePages =
            new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase)
            {
                { "UTF-8", 65001 },
                { "UTF8", 65001 },
                { "UTF_8", 65001 },
                { "ASCII", 20127 },
                { "US-ASCII", 20127 },
                { "US_ASCII", 20127 },
                { "MAC-ROMAN", 10000 },
                { "MAC_ROMAN", 10000 },
                { "MACINTOSH", 10000 },
                { "ISO8859-1", 28591 },
                { "ISO-8859-1", 28591 },
                { "ISO_8859-1", 28591 },
                { "ISO8859_1", 28591 },
                { "ISO8859-2", 28592 },
                { "ISO-8859-2", 28592 },
                { "ISO_8859-2", 28592 },
                { "ISO8859_2", 28592 },
                { "ISO8859-3", 28593 },
                { "ISO-8859-3", 28593 },
                { "ISO_8859-3", 28593 },
                { "ISO8859_3", 28593 },
                { "ISO8859-4", 28594 },
                { "ISO-8859-4", 28594 },
                { "ISO_8859-4", 28594 },
                { "ISO8859_4", 28594 },
                { "ISO8859-5", 28595 },
                { "ISO-8859-5", 28595 },
                { "ISO_8859-5", 28595 },
                { "ISO8859_5", 28595 },
                { "ISO8859-6", 28596 },
                { "ISO-8859-6", 28596 },
                { "ISO_8859-6", 28596 },
                { "ISO8859_6", 28596 },
                { "ISO8859-7", 28597 },
                { "ISO-8859-7", 28597 },
                { "ISO_8859-7", 28597 },
                { "ISO8859_7", 28597 },
                { "ISO8859-8", 28598 },
                { "ISO-8859-8", 28598 },
                { "ISO_8859-8", 28598 },
                { "ISO8859_8", 28598 },
                { "ISO8859-9", 28599 },
                { "ISO-8859-9", 28599 },
                { "ISO_8859-9", 28599 },
                { "ISO8859_9", 28599 },
                { "ISO8859-10", 28600 },
                { "ISO-8859-10", 28600 },
                { "ISO_8859-10", 28600 },
                { "ISO8859_10", 28600 },
                { "ISO8859-11", 874 },
                { "ISO-8859-11", 874 },
                { "ISO_8859-11", 874 },
                { "ISO8859_11", 874 },
                { "ISO8859-13", 28603 },
                { "ISO-8859-13", 28603 },
                { "ISO_8859-13", 28603 },
                { "ISO8859_13", 28603 },
                { "ISO8859-14", 28604 },
                { "ISO-8859-14", 28604 },
                { "ISO_8859-14", 28604 },
                { "ISO8859_14", 28604 },
                { "ISO8859-15", 28605 },
                { "ISO-8859-15", 28605 },
                { "ISO_8859-15", 28605 },
                { "ISO8859_15", 28605 },
                { "ISO8859-16", 28606 },
                { "ISO-8859-16", 28606 },
                { "ISO_8859-16", 28606 },
                { "ISO8859_16", 28606 },
                { "BIG5", 950 },
                { "BIG-5", 950 },
                { "BIG_5", 950 },
                { "GB2312", 936 },
                { "GBK", 936 },
                { "GB18030", 54936 },
                { "SJIS", 932 },
                { "SHIFT-JIS", 932 },
                { "SHIFT_JIS", 932 },
                { "JOHAB", 1361 },
                { "KSC5601", 949 },
                { "KS_C_5601", 949 },
                { "KS_C_5601-1987", 949 },
                { "EUC-KR", 949 },
                { "WANSUNG", 949 },
                { "WIN1250", 1250 },
                { "WIN1251", 1251 },
                { "WIN1252", 1252 },
                { "WIN1253", 1253 },
                { "WIN1254", 1254 },
                { "WIN1255", 1255 },
                { "WIN1256", 1256 },
                { "WIN1257", 1257 },
                { "WIN1258", 1258 },
                { "CP437", 437 },
                { "CP850", 850 },
                { "CP932", 932 },
                { "CP936", 936 },
                { "CP949", 949 },
                { "CP950", 950 },
                { "CP1250", 1250 },
                { "CP1251", 1251 },
                { "CP1252", 1252 },
                { "CP1253", 1253 },
                { "CP1254", 1254 },
                { "CP1255", 1255 },
                { "CP1256", 1256 },
                { "CP1257", 1257 },
                { "CP1258", 1258 }
            };

        public static void EnsureCodePagesRegistered()
        {
            if (providerRegistered)
            {
                return;
            }

#if !NET4X && !NETSTANDARD
            Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
            providerRegistered = true;
#elif NETSTANDARD
            try
            {
                Type providerType =
                    Type.GetType("System.Text.CodePagesEncodingProvider, System.Text.Encoding.CodePages", false) ??
                    Type.GetType("System.Text.CodePagesEncodingProvider", false);
                if (providerType != null)
                {
                    PropertyInfo instanceProperty = providerType.GetProperty("Instance", BindingFlags.Public | BindingFlags.Static);
                    object provider = instanceProperty?.GetValue(null, null);
                    if (provider is EncodingProvider encodingProvider)
                    {
                        Encoding.RegisterProvider(encodingProvider);
                    }
                }
            }
            catch
            {
                // Host runtime may not provide System.Text.Encoding.CodePages; callers fall back gracefully.
            }
            providerRegistered = true;
#else
            providerRegistered = true;
#endif
        }

        public static bool TryResolveCodePage(string name, out int codePage)
        {
            codePage = 0;
            if (string.IsNullOrWhiteSpace(name))
            {
                return false;
            }

            string trimmed = name.Trim();
            if (NamedCodePages.TryGetValue(trimmed, out codePage))
            {
                return true;
            }

            int prefixLength =
                trimmed.StartsWith("ANSI_", StringComparison.OrdinalIgnoreCase) ? 5 :
                trimmed.StartsWith("DOS_", StringComparison.OrdinalIgnoreCase) ? 4 :
                trimmed.StartsWith("DOS", StringComparison.OrdinalIgnoreCase) ? 3 : -1;
            if (prefixLength > 0 && prefixLength < trimmed.Length &&
                int.TryParse(trimmed.Substring(prefixLength), NumberStyles.None, CultureInfo.InvariantCulture, out codePage) &&
                codePage > 0)
            {
                return true;
            }

            return false;
        }

        public static bool TryDecodeMifEscape(string text, int index, out string decoded)
        {
            decoded = null;
            if (text == null || index + 7 >= text.Length)
            {
                return false;
            }

            if (text[index] != '\\' || (text[index + 1] != 'M' && text[index + 1] != 'm') || text[index + 2] != '+')
            {
                return false;
            }

            int codePage;
            switch (text[index + 3])
            {
                case '1':
                    codePage = 932; // Shift-JIS
                    break;
                case '2':
                    codePage = 950; // Big5
                    break;
                case '3':
                    codePage = 949; // Wansung / KSC-5601
                    break;
                case '4':
                    codePage = 1361; // Johab
                    break;
                case '5':
                    codePage = 936; // GB2312 / GBK
                    break;
                default:
                    return false;
            }

            int value = 0;
            for (int offset = 4; offset < 8; offset++)
            {
                int digit = HexValue(text[index + offset]);
                if (digit < 0)
                {
                    return false;
                }
                value = (value << 4) | digit;
            }

            EnsureCodePagesRegistered();
            try
            {
                Encoding encoding = Encoding.GetEncoding(codePage);
                byte[] bytes = value <= 0xFF
                    ? new[] { (byte) value }
                    : new[] { (byte) (value >> 8), (byte) (value & 0xFF) };
                decoded = encoding.GetString(bytes);
                return true;
            }
            catch
            {
                return false;
            }
        }

        private static int HexValue(char c)
        {
            if (c >= '0' && c <= '9') return c - '0';
            if (c >= 'A' && c <= 'F') return c - 'A' + 10;
            if (c >= 'a' && c <= 'f') return c - 'a' + 10;
            return -1;
        }
    }
}
