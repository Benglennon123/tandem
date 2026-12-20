// Records one app's main window to a .mov with ScreenCaptureKit, for the README demo.
//
//   swiftc -O -o record-window scripts/demo/record-window.swift
//   record-window <pid> <max seconds> <out.mov> [stop file]
//
// Captures only that window, at its pixel size, with no cursor and no audio. Other
// windows over it are left out. Stops once the stop file exists, or after the
// most seconds. Prints `started <epoch ms>` when the capture starts, so other
// tracks can line up with it. Needs Screen Recording permission for the app that
// runs it. Nothing is clicked or focused.
import AppKit
import AVFoundation
import Foundation
import ScreenCaptureKit

let args = CommandLine.arguments
guard args.count >= 4, let pid = Int32(args[1]), let seconds = Double(args[2]) else {
    FileHandle.standardError.write("usage: record-window <pid> <max seconds> <out.mov> [stop file]\n".data(using: .utf8)!)
    exit(2)
}
let out = URL(fileURLWithPath: args[3])
let stopFile = args.count > 4 ? args[4] : nil
try? FileManager.default.removeItem(at: out)

final class Recorder: NSObject, SCRecordingOutputDelegate, SCStreamDelegate {
    func recordingOutputDidFinishRecording(_ recordingOutput: SCRecordingOutput) {
        print("saved \(out.path)")
        exit(0)
    }
    func recordingOutput(_ recordingOutput: SCRecordingOutput, didFailWithError error: Error) {
        FileHandle.standardError.write("recording failed: \(error)\n".data(using: .utf8)!)
        exit(1)
    }
    func stream(_ stream: SCStream, didStopWithError error: Error) {
        FileHandle.standardError.write("stream stopped: \(error)\n".data(using: .utf8)!)
        exit(1)
    }
}

_ = NSApplication.shared
let recorder = Recorder()
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        let windows = content.windows.filter { $0.owningApplication?.processID == pid && $0.windowLayer == 0 }
        guard let window = windows.max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else {
            FileHandle.standardError.write("no window on screen for pid \(pid)\n".data(using: .utf8)!)
            exit(1)
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        let scale = CGFloat(filter.pointPixelScale)
        config.width = Int(window.frame.width * scale)
        config.height = Int(window.frame.height * scale)
        config.minimumFrameInterval = CMTime(value: 1, timescale: 30)
        config.showsCursor = false
        config.capturesAudio = false
        config.ignoreShadowsSingleWindow = true

        let recordingConfig = SCRecordingOutputConfiguration()
        recordingConfig.outputURL = out
        recordingConfig.outputFileType = .mov
        recordingConfig.videoCodecType = .h264
        let output = SCRecordingOutput(configuration: recordingConfig, delegate: recorder)

        let stream = SCStream(filter: filter, configuration: config, delegate: recorder)
        try stream.addRecordingOutput(output)
        try await stream.startCapture()
        let started = Int(Date().timeIntervalSince1970 * 1000)
        fputs("recording \(config.width)x\(config.height)\nstarted \(started)\n", stdout)
        fflush(stdout)
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if let stopFile, FileManager.default.fileExists(atPath: stopFile) { break }
            try await Task.sleep(nanoseconds: 100_000_000)
        }
        try await stream.stopCapture()
        // The finish callback does not always come once the stream stops. The file
        // is complete by then, so give it a moment and go.
        try await Task.sleep(nanoseconds: 1_500_000_000)
        print("saved \(out.path)")
        exit(0)
    } catch {
        FileHandle.standardError.write("\(error)\n".data(using: .utf8)!)
        exit(1)
    }
}
RunLoop.main.run()
