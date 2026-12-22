import Foundation

/// Fast, allocation-lean BlurHash decoder with precomputed 1D cosine tables,
/// ASCII base-83 LUT, and sRGB/linear LUTs. Small outputs (12×18 or 20×12) are
/// enough for a placeholder behind artwork.
public enum BlurHash {
    public struct Pixels: Sendable {
        public let width: Int
        public let height: Int
        /// Row-major RGBA, 4 bytes per pixel.
        public let rgba: [UInt8]
    }

    private static let linearLutSize = 4096
    private static let maxDimension = 1024

    static let decodeTable: [Int8] = {
        var table = [Int8](repeating: -1, count: 128)
        let chars = Array("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~".utf8)
        for (i, byte) in chars.enumerated() {
            table[Int(byte)] = Int8(i)
        }
        return table
    }()

    static let srgbToLinearTable: [Float] = (0..<256).map { i in
        let x = Double(i) / 255.0
        return Float(x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4))
    }

    static let linearToSrgbTable: [UInt8] = (0...linearLutSize).map { i in
        let x = Double(i) / Double(linearLutSize)
        let s = x <= 0.0031308 ? x * 12.92 : 1.055 * pow(x, 1.0 / 2.4) - 0.055
        let clamped = min(255.0, max(0.0, (s * 255.0 + 0.5).rounded(.down)))
        return UInt8(clamped)
    }

    public static func decode(_ hash: String, width: Int = 16, height: Int = 16, punch: Float = 1) -> Pixels? {
        guard width > 0, height > 0, width <= maxDimension, height <= maxDimension else { return nil }
        let bytes = Array(hash.utf8)
        guard bytes.count >= 6, let sizeFlag = decode83(bytes, from: 0, to: 1) else { return nil }
        let cx = sizeFlag % 9 + 1
        let cy = sizeFlag / 9 + 1
        let componentCount = cx * cy
        guard bytes.count == 4 + 2 * componentCount,
              let quant = decode83(bytes, from: 1, to: 2),
              let dc = decode83(bytes, from: 2, to: 6) else { return nil }

        let maximum = Float(quant + 1) / 166.0 * punch
        var colors = [Float](repeating: 0, count: componentCount * 3)
        colors[0] = srgbToLinearTable[(dc >> 16) & 255]
        colors[1] = srgbToLinearTable[(dc >> 8) & 255]
        colors[2] = srgbToLinearTable[dc & 255]

        let inv9: Float = 1.0 / 9.0
        for i in 1..<componentCount {
            let start = 4 + i * 2
            guard let ac = decode83(bytes, from: start, to: start + 2) else { return nil }
            let o = i * 3
            colors[o] = signPow2(Float(ac / 361 - 9) * inv9) * maximum
            colors[o + 1] = signPow2(Float(ac / 19 % 19 - 9) * inv9) * maximum
            colors[o + 2] = signPow2(Float(ac % 19 - 9) * inv9) * maximum
        }

        // Precompute 1D cosine tables: O(width*cx + height*cy) instead of O(width*height*cx*cy).
        var cosX = [Float](repeating: 0, count: width * cx)
        let piOverW = Float.pi / Float(width)
        for x in 0..<width {
            let row = x * cx
            let base = piOverW * Float(x)
            for i in 0..<cx {
                cosX[row + i] = cos(base * Float(i))
            }
        }
        var cosY = [Float](repeating: 0, count: height * cy)
        let piOverH = Float.pi / Float(height)
        for y in 0..<height {
            let row = y * cy
            let base = piOverH * Float(y)
            for j in 0..<cy {
                cosY[row + j] = cos(base * Float(j))
            }
        }

        var rgba = [UInt8](repeating: 255, count: width * height * 4)
        let lutScale = Float(linearLutSize)
        rgba.withUnsafeMutableBufferPointer { outBuf in
            colors.withUnsafeBufferPointer { cBuf in
                cosX.withUnsafeBufferPointer { cxBuf in
                    cosY.withUnsafeBufferPointer { cyBuf in
                        linearToSrgbTable.withUnsafeBufferPointer { srgbBuf in
                            for y in 0..<height {
                                let yRow = y * cy
                                let pixelRow = y * width * 4
                                for x in 0..<width {
                                    let xRow = x * cx
                                    var r: Float = 0, g: Float = 0, b: Float = 0
                                    for j in 0..<cy {
                                        let basisY = cyBuf[yRow + j]
                                        let cRow = j * cx
                                        for i in 0..<cx {
                                            let basis = cxBuf[xRow + i] * basisY
                                            let o = (cRow + i) * 3
                                            r += cBuf[o] * basis
                                            g += cBuf[o + 1] * basis
                                            b += cBuf[o + 2] * basis
                                        }
                                    }
                                    let o = pixelRow + x * 4
                                    outBuf[o] = r <= 0 ? 0 : (r >= 1 ? 255 : srgbBuf[Int(r * lutScale + 0.5)])
                                    outBuf[o + 1] = g <= 0 ? 0 : (g >= 1 ? 255 : srgbBuf[Int(g * lutScale + 0.5)])
                                    outBuf[o + 2] = b <= 0 ? 0 : (b >= 1 ? 255 : srgbBuf[Int(b * lutScale + 0.5)])
                                }
                            }
                        }
                    }
                }
            }
        }
        return Pixels(width: width, height: height, rgba: rgba)
    }

    @inline(__always)
    private static func decode83(_ bytes: [UInt8], from start: Int, to end: Int) -> Int? {
        var out = 0
        for idx in start..<end {
            let b = bytes[idx]
            guard b < 128 else { return nil }
            let d = decodeTable[Int(b)]
            guard d >= 0 else { return nil }
            out = out * 83 + Int(d)
        }
        return out
    }

    @inline(__always)
    private static func signPow2(_ v: Float) -> Float {
        v * abs(v)
    }
}
