import Foundation
import CoreAudio

func emit(_ object: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: object) {
        FileHandle.standardOutput.write(data + Data([10]))
    }
}
func check(_ status: OSStatus, _ operation: String) throws {
    if status != noErr { throw NSError(domain: "\(operation) failed (\(status)). Allow Overseer Audio in System Settings → Privacy & Security → Screen & System Audio Recording, then toggle capture off/on.", code: Int(status)) }
}
// Both the system trace and app meters are input-only observers. Neither
// owns a playback device or participates in the mixer's gain path.
@available(macOS 14.2, *)
final class AudioTap {
    private var tap: AudioObjectID = 0
    private var device: AudioObjectID = 0
    private var io: AudioDeviceIOProcID?

    deinit {
        if device != 0 {
            if let io { AudioDeviceStop(device, io); AudioDeviceDestroyIOProcID(device, io) }
            AudioHardwareDestroyAggregateDevice(device)
        }
        if tap != 0 { AudioHardwareDestroyProcessTap(tap) }
    }

    func start(_ desc: CATapDescription, _ callback: @escaping AudioDeviceIOBlock) throws {
        desc.name = "Overseer Audio"
        desc.isPrivate = true
        desc.muteBehavior = .unmuted
        try check(AudioHardwareCreateProcessTap(desc, &tap), "Create audio tap")
        var format = AudioStreamBasicDescription()
        var size = UInt32(MemoryLayout.size(ofValue: format))
        var address = AudioObjectPropertyAddress(mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        try check(AudioObjectGetPropertyData(tap, &address, 0, nil, &size, &format), "Read audio format")
        guard format.mFormatID == kAudioFormatLinearPCM, format.mBitsPerChannel == 32, format.mFormatFlags & kAudioFormatFlagIsFloat != 0 else {
            throw NSError(domain: "Unsupported audio sample format", code: 1)
        }
        let config: [String: Any] = [
            kAudioAggregateDeviceNameKey: "Overseer Audio",
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: desc.uuid.uuidString, kAudioSubTapDriftCompensationKey: true]]
        ]
        try check(AudioHardwareCreateAggregateDevice(config as CFDictionary, &device), "Create capture device")
        try check(AudioDeviceCreateIOProcIDWithBlock(&io, device, nil, callback), "Create audio callback")
        try check(AudioDeviceStart(device, io), "Start capture")
    }
}

final class Peak {
    private let lock = NSLock()
    private var maximum: Float?

    func add(_ input: UnsafePointer<AudioBufferList>) {
        var peak: Float = 0
        var sampled = false
        for buffer in UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input)) {
            guard let data = buffer.mData, buffer.mDataByteSize >= 4 else { continue }
            sampled = true
            let samples = data.assumingMemoryBound(to: Float.self)
            for i in 0..<(Int(buffer.mDataByteSize) / 4) where samples[i].isFinite {
                peak = max(peak, abs(samples[i]))
            }
        }
        guard sampled, lock.try() else { return }
        maximum = max(maximum ?? 0, min(1, peak))
        lock.unlock()
    }

    func take() -> Float? {
        lock.lock()
        defer { maximum = nil; lock.unlock() }
        return maximum
    }
}

if #available(macOS 14.2, *) {
    do {
        let system = AudioTap()
        let desc = CATapDescription(stereoGlobalTapButExcludeProcesses: [])
        let lock = NSLock()
        var latest = [[Float]](repeating: [Float](repeating: 0, count: 64), count: 2)
        var received = false
        try system.start(desc) { _, input, _, _, _ in
            // No allocation, I/O or waiting on the real-time audio thread.
            guard lock.try() else { return }
            defer { lock.unlock() }
            let buffers = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            var sampled = false
            for channel in 0..<2 {
                guard !buffers.isEmpty else { continue }
                let buffer = buffers[min(channel, buffers.count - 1)]
                let channels = max(1, Int(buffer.mNumberChannels))
                let offset = buffers.count > 1 ? 0 : min(channel, channels - 1)
                let frames = Int(buffer.mDataByteSize) / (4 * channels)
                guard frames > 0, let raw = buffer.mData else { continue }
                sampled = true
                let samples = raw.assumingMemoryBound(to: Float.self)
                for bucket in 0..<64 {
                    var peak: Float = 0
                    for frame in (bucket * frames / 64)..<max(bucket * frames / 64 + 1, (bucket + 1) * frames / 64) {
                        let v = samples[min(frame, frames - 1) * channels + offset]
                        if v.isFinite && abs(v) > abs(peak) { peak = min(1, max(-1, v)) }
                    }
                    latest[channel][bucket] = peak
                }
            }
            received = sampled
        }
        emit(["status": "Waiting for audio / macOS permission"])
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now(), repeating: .microseconds(16_667), leeway: .milliseconds(1))
        var meters: [String: Peak] = [:]
        var tick = 0
        timer.setEventHandler {
            tick = (tick + 1) % 4
            if tick == 0 && !meters.isEmpty {
                emit(["peaks": meters.compactMapValues { $0.take() }])
            }
            lock.lock()
            let frame = latest.map { $0.map { $0 } }
            let ready = received
            received = false
            lock.unlock()
            if ready { emit(["status": "Live system output · stereo", "channels": frame]) }
        }
        timer.resume()
        DispatchQueue.global().async {
            // Keep HAL setup and teardown off the waveform timer. Reuse taps
            // across unchanged app groups, even when the mixer order changes.
            var active: [String: (ids: [AudioObjectID], tap: AudioTap, peak: Peak)] = [:]
            while let line = readLine() {
                guard let groups = try? JSONDecoder().decode([String: [AudioObjectID]].self, from: Data(line.utf8)) else { continue }
                active = active.filter { groups[$0.key] == $0.value.ids }
                for (key, ids) in groups where active[key] == nil && !ids.isEmpty {
                    let observer = AudioTap()
                    let peak = Peak()
                    do {
                        try observer.start(CATapDescription(stereoMixdownOfProcesses: ids)) { _, input, _, _, _ in
                            peak.add(input)
                        }
                        active[key] = (ids, observer, peak)
                    } catch { continue } // A process may have exited since discovery.
                }
                let next = active.mapValues { $0.peak }
                DispatchQueue.main.async { meters = next }
            }
            active.removeAll()
            DispatchQueue.main.async {
                timer.cancel()
                CFRunLoopStop(CFRunLoopGetMain())
            }
        }
        withExtendedLifetime(system) { CFRunLoopRun() }
    } catch {
        emit(["status": (error as NSError).domain])
        exit(1)
    }
} else {
    emit(["status": "Audio capture requires macOS 14.2 or later"])
}
