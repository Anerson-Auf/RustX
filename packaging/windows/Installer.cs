// Compare the two entries produced by setup.iss (zip/3, non-solid) without
// launching Setup or writing an extracted executable.
using System;
using System.IO;
using System.IO.Compression;
using System.Security.Cryptography;

namespace RustX.Packaging
{
    public static class Installer
    {
        private static readonly byte[] Marker = { (byte)'z', (byte)'l', (byte)'b', 0x1a };

        // Inno Setup normalizes relative x86 CALL/JMP offsets before compression.
        // Its executable filter restarts at each 64 KiB boundary.
        private static void RestoreInstructions(Span<byte> block, int offset)
        {
            for (int i = 0; i + 4 < block.Length; i++)
            {
                if (block[i] != 0xe8 && block[i] != 0xe9) continue;
                byte high = block[i + 4];
                if (high == 0 || high == 255)
                {
                    int absolute = block[i + 1] | (block[i + 2] << 8) | (block[i + 3] << 16);
                    int relative = (absolute - (offset + i + 5)) & 0xffffff;
                    block[i + 1] = (byte)relative;
                    block[i + 2] = (byte)(relative >> 8);
                    block[i + 3] = (byte)(relative >> 16);
                    if (relative >= 0x800000) block[i + 4] = (byte)(255 - high);
                }
                i += 4;
            }
        }

        public static void Verify(string setup, string binary, string publicKey)
        {
            using var input = File.OpenRead(setup);
            if (input.Length < 1024 || input.Length > 256 * 1024 * 1024)
                throw new InvalidDataException("Unexpected installer size");
            byte[] bytes = new byte[(int)input.Length];
            input.ReadExactly(bytes);
            byte[] block = new byte[65536];
            int start = 0;
            foreach (string expected in new[] { binary, publicKey })
            {
                using var original = File.OpenRead(expected);
                if (original.Length < 1 || original.Length > 256 * 1024 * 1024)
                    throw new InvalidDataException("Unexpected payload size");
                int marker = bytes.AsSpan(start).IndexOf(Marker);
                if (marker < 0) throw new InvalidDataException("Missing installer payload");
                start += marker + Marker.Length;
                using var compressed = new MemoryStream(bytes, start, bytes.Length - start, false);
                using var reader = new ZLibStream(compressed, CompressionMode.Decompress);
                using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
                int offset = 0;
                while (offset < original.Length)
                {
                    int length = (int)Math.Min(block.Length, original.Length - offset);
                    reader.ReadExactly(block.AsSpan(0, length));
                    if (expected == binary) RestoreInstructions(block.AsSpan(0, length), offset);
                    hash.AppendData(block, 0, length);
                    offset += length;
                }
                if (reader.ReadByte() != -1 || !hash.GetHashAndReset().AsSpan().SequenceEqual(SHA256.HashData(original)))
                    throw new InvalidDataException("Installer payload mismatch: " + Path.GetFileName(expected));
                // ZLibStream may read ahead into the next header.
                start += (int)Math.Max(0, compressed.Position - block.Length);
            }
        }
    }
}
