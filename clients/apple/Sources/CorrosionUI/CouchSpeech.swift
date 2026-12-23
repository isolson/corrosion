#if os(macOS)
import Speech
import AVFoundation
import SwiftUI

@MainActor protocol SpeechSource: AnyObject {
    func start() async throws -> AsyncThrowingStream<String, Error>
    func stop()
}

final class LocalSpeech: SpeechSource {
    enum Failure: Error { case unavailable }
    private var engine: AVAudioEngine?
    private var recognition: SFSpeechRecognitionTask?
    private var timeout: Task<Void, Never>?

    func start() async throws -> AsyncThrowingStream<String, Error> {
        // A bare SwiftPM executable has no usage strings. Never invoke TCC there.
        guard Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") != nil,
              Bundle.main.object(forInfoDictionaryKey: "NSSpeechRecognitionUsageDescription") != nil,
              AVCaptureDevice.default(for: .audio) != nil,
              [.authorized, .notDetermined].contains(AVCaptureDevice.authorizationStatus(for: .audio)),
              [.authorized, .notDetermined].contains(SFSpeechRecognizer.authorizationStatus()),
              let recognizer = SFSpeechRecognizer(), recognizer.supportsOnDeviceRecognition,
              recognizer.isAvailable, await AVCaptureDevice.requestAccess(for: .audio) else { throw Failure.unavailable }
        try Task.checkCancellation()
        let authorized = await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0 == .authorized) }
        }
        try Task.checkCancellation()
        guard authorized else { throw Failure.unavailable }
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Failure.unavailable }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        let (stream, output) = AsyncThrowingStream<String, Error>.makeStream()
        self.engine = engine
        recognition = recognizer.recognitionTask(with: request, resultHandler: Self.handler(output))
        Self.install(input, format, request)
        try engine.start()
        timeout = Task {
            try? await Task.sleep(for: .seconds(12))
            if !Task.isCancelled { output.finish() }
        }
        return stream
    }

    // AVFoundation and Speech invoke these closures off the main actor.
    nonisolated private static func install(_ node: AVAudioInputNode, _ format: AVAudioFormat, _ request: SFSpeechAudioBufferRecognitionRequest) {
        node.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in request.append(buffer) }
    }

    nonisolated private static func handler(_ output: AsyncThrowingStream<String, Error>.Continuation)
        -> (SFSpeechRecognitionResult?, Error?) -> Void {
        { result, error in
            if let result {
                output.yield(result.bestTranscription.formattedString)
                if result.isFinal { output.finish() }
            }
            if let error { output.finish(throwing: error) }
        }
    }

    func stop() {
        timeout?.cancel()
        engine?.stop()
        engine?.inputNode.removeTap(onBus: 0)
        engine = nil
        recognition?.cancel()
        recognition = nil
    }
}

struct CouchKeyboard: View {
    let remote: CouchRemote
    var body: some View {
        VStack(spacing: 14) {
            if remote.listening { Label("Listening…", systemImage: "mic.fill") }
            if !remote.hint.isEmpty { Text(remote.hint) }
            if remote.keyboard {
                Text(remote.field?.wrappedValue ?? "").lineLimit(1).frame(height: 36)
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(96)), count: 8), spacing: 10) {
                    ForEach(CouchRemote.keys.indices, id: \.self) { index in
                        Button {
                            remote.key = index
                            remote.handle(.select)
                        } label: {
                            Text(CouchRemote.keys[index]).frame(width: 94, height: 52)
                                .foregroundStyle(remote.key == index ? .black : .white)
                                .background(remote.key == index ? .white : Color.gray.opacity(0.35), in: .rect(cornerRadius: 10))
                        }.buttonStyle(.plain)
                    }
                }
            }
        }
        .font(.system(size: 24, weight: .semibold))
        .padding(26).background(.black.opacity(0.96), in: .rect(cornerRadius: 24)).padding()
    }
}

struct RemoteField: View {
    @Environment(\.couch) var remote
    @FocusState private var focused: Bool
    @Binding var text: String
    var prompt: String
    var body: some View {
        if remote?.active == true {
            Button { remote?.attach($text); remote?.input(.keyboard) } label: {
                Label(text.isEmpty ? prompt : text, systemImage: "keyboard").lineLimit(1)
            }.glassPillStyle()
        } else {
            TextField(prompt, text: $text).textFieldStyle(.roundedBorder)
                .focused($focused)
                .onChange(of: remote?.textFocusRequest, initial: true) { _, request in
                    if (request ?? 0) > 0 && remote?.player == nil { focused = true }
                }
        }
    }
}
#endif
