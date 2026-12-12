import CoreAudio
import Foundation

private let output = kAudioObjectPropertyScopeOutput
private let input = kAudioObjectPropertyScopeInput

private struct MixerError: Error {
    let message: String
    init(_ message: String) { self.message = message }
}

private func check(_ status: OSStatus, _ operation: String) throws {
    if status != noErr { throw MixerError("\(operation) (\(status))") }
}

private func validFormat(_ format: AudioStreamBasicDescription, planar: Bool = false) -> Bool {
    let flags = format.mFormatFlags
    let split = flags & kAudioFormatFlagIsNonInterleaved != 0
    return format.mFormatID == kAudioFormatLinearPCM && format.mBitsPerChannel == 32
        && flags & kAudioFormatFlagIsFloat != 0 && flags & kAudioFormatFlagIsBigEndian == 0
        && format.mChannelsPerFrame > 0 && (!split || planar)
        && format.mBytesPerFrame == (split ? 4 : 4 * format.mChannelsPerFrame)
        && format.mSampleRate.isFinite && format.mSampleRate > 0
}

// Follow the app's actual output. Never redirect a call or a pinned player
// to the speakers just because the system default changed.
private struct Route: Equatable {
    let objects: [AudioObjectID]
    let device: AudioObjectID
    let uid: String
    let rate: Double
    let streams: [AudioObjectID]
    let width: Int

    init(_ processes: [PlayingProcess]) throws {
        let objects = processes.map(\.object).sorted()
        let devices = Set(objects.flatMap { ids($0, kAudioProcessPropertyDevices, output) })
        guard devices.count == 1, let id = devices.first, id != 0,
              read(id, kAudioDevicePropertyDeviceIsAlive, UInt32(0)) == 1,
              let uid = string(id, kAudioDevicePropertyDeviceUID), !uid.isEmpty,
              let rate = read(id, kAudioDevicePropertyNominalSampleRate, Double(0)),
              (8000...768000).contains(rate) else { throw MixerError("Need one active output") }
        let streams = ids(id, kAudioDevicePropertyStreams, output)
        let width = Int(channels(id, output))
        guard width > 0, width <= 64, !streams.isEmpty, width <= 2 || streams.count == 1,
              read(id, kAudioDevicePropertyTransportType, UInt32(0)) != kAudioDeviceTransportTypeAggregate
        else { throw MixerError("Unsupported output layout") }
        self.objects = objects
        self.device = id
        self.uid = uid
        self.rate = rate
        self.streams = streams
        self.width = width
    }
}

@available(macOS 15, *)
private final class Playback {
    let route: Route
    private var tap: AudioObjectID = 0
    private var aggregate: AudioObjectID = 0
    private var io: AudioDeviceIOProcID?
    private var renderer: MixerRender?
    private var cycles: UInt64 = 0
    private var firstRender: TimeInterval?
    private var lastPlaying = ProcessInfo.processInfo.systemUptime

    // Keep short pauses on the same attenuated path. Never hold onto a
    // vanished client or keep the output device awake indefinitely.
    func keepPaused(_ objects: [AudioObjectID]) -> Bool {
        ProcessInfo.processInfo.systemUptime - lastPlaying < 15
            && route.objects.allSatisfy(objects.contains)
            && read(route.device, kAudioDevicePropertyDeviceIsAlive, UInt32(0)) == 1
    }

    var stable: Bool { firstRender.map { advanced - $0 >= 10 } ?? false }
    private var advanced = ProcessInfo.processInfo.systemUptime

    init(_ route: Route) { self.route = route }

    func start(_ percent: Int) throws {
        // Preserve a wide device's native channels instead of attenuating
        // them twice by first folding the entire stream down to stereo.
        let wide = route.width > 2
        let description = wide
            ? CATapDescription(processes: route.objects, deviceUID: route.uid, stream: 0)
            : CATapDescription(stereoMixdownOfProcesses: route.objects)
        description.name = "Overseer Mixer"
        description.isPrivate = true
        description.muteBehavior = .mutedWhenTapped
        try check(AudioHardwareCreateProcessTap(description, &tap), "Allow System Audio Recording")
        guard let format = read(tap, kAudioTapPropertyFormat, AudioStreamBasicDescription()),
              validFormat(format), format.mChannelsPerFrame == (wide ? route.width : 2)
        else { throw MixerError("Unsupported tap format") }

        let config: [String: Any] = [
            kAudioAggregateDeviceNameKey: description.name,
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceMainSubDeviceKey: route.uid,
            kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: route.uid]],
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString,
                                              kAudioSubTapDriftCompensationKey: true]],
        ]
        try check(AudioHardwareCreateAggregateDevice(config as CFDictionary, &aggregate), "Create mixer")
        let inputs = ids(aggregate, kAudioDevicePropertyStreams, input)
        let hardware = ids(route.device, kAudioDevicePropertyStreams, input)
        guard inputs.count == hardware.count + 1, let last = inputs.last,
              let tapStream = read(last, kAudioStreamPropertyVirtualFormat, AudioStreamBasicDescription()),
              validFormat(tapStream), tapStream.mChannelsPerFrame == format.mChannelsPerFrame,
              outputsValid() else { throw MixerError("Unsupported stream layout") }

        let render = MixerRender(percent: percent, tapIndex: hardware.count,
                                 channels: Int(format.mChannelsPerFrame),
                                 outputChannels: route.width, rate: route.rate)
        renderer = render
        try check(AudioDeviceCreateIOProcIDWithBlock(&io, aggregate, nil) { @Sendable _, source, _, dest, _ in
            render.process(source, dest)
        }, "Create mixer callback")
        guard let io else { throw MixerError("Missing audio callback") }
        if !hardware.isEmpty {
            // Disable the physical inputs for this callback as well as
            // validating the tap's exact slot on every render.
            let offset = MemoryLayout<AudioHardwareIOProcStreamUsage>.offset(of: \.mStreamIsOn)!
            let size = offset + 4 * inputs.count
            let usage = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 8)
            defer { usage.deallocate() }
            memset(usage, 0, size)
            usage.storeBytes(of: io, as: AudioDeviceIOProcID.self)
            usage.storeBytes(of: UInt32(inputs.count), toByteOffset: offset - 4, as: UInt32.self)
            usage.storeBytes(of: UInt32(1), toByteOffset: size - 4, as: UInt32.self)
            var key = address(kAudioDevicePropertyIOProcStreamUsage, input)
            try check(AudioObjectSetPropertyData(aggregate, &key, 0, nil, UInt32(size), usage), "Isolate audio tap")
        }
        try check(AudioDeviceStart(aggregate, io), "Start mixer")
        advanced = ProcessInfo.processInfo.systemUptime
    }

    private func outputsValid() -> Bool {
        var total = 0
        for stream in ids(aggregate, kAudioDevicePropertyStreams, output) {
            guard let f = read(stream, kAudioStreamPropertyVirtualFormat, AudioStreamBasicDescription()),
                  validFormat(f, planar: true), f.mSampleRate == route.rate else { return false }
            total += Int(f.mChannelsPerFrame)
        }
        return total == route.width
    }

    func set(_ percent: Int) { renderer?.target.store(UInt32(percent), ordering: .relaxed) }

    func health() throws -> String {
        let now = ProcessInfo.processInfo.systemUptime
        lastPlaying = now
        guard let renderer, read(aggregate, kAudioDevicePropertyDeviceIsAlive, UInt32(0)) == 1,
              outputsValid() else { throw MixerError("Output changed") }
        let count = renderer.progress.load(ordering: .relaxed)
        if cycles != count {
            if firstRender == nil { firstRender = now }
            cycles = count
            advanced = now
        }
        if now - advanced >= 1.5 { throw MixerError("Audio stalled · check System Audio Recording") }
        return cycles == 0 ? "starting" : "mixed"
    }

    func stop() {
        if let io {
            AudioDeviceStop(aggregate, io)
            AudioDeviceDestroyIOProcID(aggregate, io)
            self.io = nil
        }
        if aggregate != 0 { AudioHardwareDestroyAggregateDevice(aggregate); aggregate = 0 }
        if tap != 0 { AudioHardwareDestroyProcessTap(tap); tap = 0 }
        renderer = nil
    }

    deinit { stop() }
}

@available(macOS 15, *)
private final class Mixer {
    private var levels: [String: Int] = [:]
    private var active: [String: Playback] = [:]
    private var failures: [String: (route: Route, reason: String, retry: Bool)] = [:]
    private var reported: [String: String] = [:]

    // React promptly to output switches and resumes. The timer also covers
    // new processes and drivers that miss notifications.
    private var watched: [AudioObjectID: String] = [:]
    private lazy var changed: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
        self?.refresh()
    }

    private func watch(_ playing: [PlayingProcess], objects: [AudioObjectID]) {
        var next = watched.filter { levels[$0.value] != nil && objects.contains($0.key) }
        for process in playing where levels[process.key] != nil {
            next[process.object] = process.key
        }
        let previous = Set(watched.keys)
        for id in previous.symmetricDifference(next.keys) {
            for var key in [address(kAudioProcessPropertyIsRunningOutput),
                            address(kAudioProcessPropertyDevices, output)] {
                if next[id] != nil {
                    AudioObjectAddPropertyListenerBlock(id, &key, .main, changed)
                } else {
                    AudioObjectRemovePropertyListenerBlock(id, &key, .main, changed)
                }
            }
        }
        watched = next
    }

    func change(_ requested: [String: Int]) {
        let next = requested.filter { (0...200).contains($0.value) && $0.value != 100 }
        for key in levels.keys where next[key] == nil {
            active.removeValue(forKey: key)?.stop()
            failures[key] = nil
        }
        for (key, percent) in next where percent != levels[key] {
            failures[key] = nil
            active[key]?.set(percent)
        }
        let needsRefresh = next.keys.contains { active[$0] == nil } || next.count != levels.count
        levels = next
        if needsRefresh { refresh() }
    }

    func refresh() {
        let objects = ids(system, kAudioHardwarePropertyProcessObjectList)
        let processes = playingProcesses(objects)
        watch(processes, objects: objects)
        let playing = Dictionary(grouping: processes, by: \.key)
        var states: [String: String] = [:]
        for (key, percent) in levels {
            guard let members = playing[key] else {
                if active[key]?.keepPaused(objects) != true {
                    active.removeValue(forKey: key)?.stop()
                }
                failures[key] = nil
                states[key] = "idle"
                continue
            }
            var current: Route?
            do {
                let route = try Route(members)
                current = route
                if let failed = failures[key], failed.route == route, !failed.retry {
                    states[key] = failed.reason
                    continue
                }
                if active[key]?.route != route {
                    active.removeValue(forKey: key)?.stop()
                    let playback = Playback(route)
                    try playback.start(percent)
                    active[key] = playback
                }
                states[key] = try active[key]?.health()
                // One callback after a rebuild is not enough. A flapping
                // device must not cycle between silence and full volume.
                if active[key]?.stable == true { failures[key] = nil }
            } catch {
                // Fail open first. Only one automatic rebuild per stalled
                // route until sustained playback, a route change or user input.
                active.removeValue(forKey: key)?.stop()
                let reason = (error as? MixerError)?.message ?? "Audio unavailable"
                let retry = current != nil && failures[key]?.route != current
                if let current { failures[key] = (current, reason, retry) }
                states[key] = retry ? "retry" : reason
            }
        }
        if reported != states, let data = try? JSONEncoder().encode(states) {
            reported = states
            try? FileHandle.standardOutput.write(contentsOf: data + Data([10]))
        }
    }

    func shutdown() -> Never {
        for (key, playback) in active where levels[key] != 0 { playback.set(100) }
        if !active.isEmpty { usleep(40_000) }
        watch([], objects: [])
        for playback in active.values { playback.stop() }
        exit(0)
    }
}

@main
enum MixerMain {
    static func main() {
        guard #available(macOS 15, *) else { exit(2) }
        signal(SIGPIPE, SIG_IGN)
        let mixer = Mixer()
        // The pipe is owned solely by Overseer. EOF also covers a parent
        // crash, SIGKILL and a terminal disappearing without a quit event.
        DispatchQueue.global().async {
            while let line = readLine(),
                  let levels = try? JSONDecoder().decode([String: Int].self, from: Data(line.utf8)) {
                DispatchQueue.main.async { mixer.change(levels) }
            }
            DispatchQueue.main.async { mixer.shutdown() }
            DispatchQueue.global().asyncAfter(deadline: .now() + 1) { _exit(1) }
        }
        let signals = [SIGTERM, SIGINT, SIGHUP].map { number in
            signal(number, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: number, queue: .main)
            source.setEventHandler { mixer.shutdown() }
            source.resume()
            return source
        }
        // If a synchronous HAL operation itself hangs, the main queue can
        // no longer release other taps. Exit the private client as a last resort.
        let watchdog = DispatchSource.makeTimerSource(queue: .global())
        watchdog.setEventHandler { _exit(3) }
        watchdog.schedule(deadline: .now() + 10)
        watchdog.resume()
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now() + 0.4, repeating: 0.4, leeway: .milliseconds(40))
        timer.setEventHandler {
            mixer.refresh()
            watchdog.schedule(deadline: .now() + 10)
        }
        timer.resume()
        withExtendedLifetime((signals, timer)) { RunLoop.main.run() }
    }
}
