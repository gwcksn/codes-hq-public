// Renders the SVG icon as the 1024 px PNG a macOS .icns is made from, sized
// to Apple's icon grid (the rounded square fills 824 of the 1024 px).
//   swift icon.swift codes-hq.svg out.png
import AppKit

let args = CommandLine.arguments
guard args.count == 3, let svg = NSImage(contentsOfFile: args[1]) else {
    FileHandle.standardError.write("usage: swift icon.swift <in.svg> <out.png>\n".data(using: .utf8)!)
    exit(1)
}
let side = 1024
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8,
                           samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                           bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
// The SVG's square is 240 of its 256 units; scale that to 824 px.
let drawn = 824.0 * 256.0 / 240.0
let inset = (Double(side) - drawn) / 2
svg.draw(in: NSRect(x: inset, y: inset, width: drawn, height: drawn))
NSGraphicsContext.restoreGraphicsState()
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))
