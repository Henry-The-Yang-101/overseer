import AppKit
import CoreAudio

func address(_ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal, _ element: UInt32 = kAudioObjectPropertyElementMain) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: element)
}
func read<T: BitwiseCopyable>(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector, _ initial: T, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal, _ element: UInt32 = kAudioObjectPropertyElementMain) -> T? {
    var key = address(selector, scope, element), value = initial
    var size = UInt32(MemoryLayout<T>.size)
    guard AudioObjectGetPropertyData(id, &key, 0, nil, &size, &value) == noErr else { return nil }
    return value
}
func string(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> String? {
    var key = address(selector), value: Unmanaged<CFString>? = nil
    var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
    guard AudioObjectGetPropertyData(id, &key, 0, nil, &size, &value) == noErr else { return nil }
    return value?.takeRetainedValue() as String?
}
func ids(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> [AudioObjectID] {
    var key = address(selector, scope), size: UInt32 = 0
    guard AudioObjectGetPropertyDataSize(id, &key, 0, nil, &size) == noErr, size > 0, size < 65536 else { return [] }
    var values = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
    guard AudioObjectGetPropertyData(id, &key, 0, nil, &size, &values) == noErr else { return [] }
    return Array(values.prefix(Int(size) / MemoryLayout<AudioObjectID>.size))
}
func channels(_ id: AudioObjectID, _ scope: AudioObjectPropertyScope) -> UInt32 {
    var key = address(kAudioDevicePropertyStreamConfiguration, scope), size: UInt32 = 0
    guard AudioObjectGetPropertyDataSize(id, &key, 0, nil, &size) == noErr, size >= MemoryLayout<AudioBufferList>.size, size < 65536 else { return 0 }
    let raw = UnsafeMutableRawPointer.allocate(byteCount: Int(size), alignment: MemoryLayout<AudioBufferList>.alignment)
    defer { raw.deallocate() }
    guard AudioObjectGetPropertyData(id, &key, 0, nil, &size, raw) == noErr else { return 0 }
    return UnsafeMutableAudioBufferListPointer(raw.assumingMemoryBound(to: AudioBufferList.self)).reduce(0) { $0 + $1.mNumberChannels }
}
let system = AudioObjectID(kAudioObjectSystemObject)

// Keep the original process identity for Now Playing. For the mixer, group
// embedded helpers (e.g. Chromium audio services) by the enclosing .app.
// Standalone players stay separate even when launched by the same terminal.
struct PlayingProcess {
    let object: AudioObjectID
    let pid: pid_t
    let bundle: String
    let name: String
    let key: String
    let displayName: String
}

func playingProcesses(_ objects: [AudioObjectID]? = nil) -> [PlayingProcess] {
    guard #available(macOS 14.2, *) else { return [] }
    let processes = objects ?? ids(system, kAudioHardwarePropertyProcessObjectList)
    return processes.compactMap { id in
        guard read(id, kAudioProcessPropertyIsRunningOutput, UInt32(0)) == 1,
              let pid = read(id, kAudioProcessPropertyPID, pid_t(0)), pid > 0, pid != getpid()
        else { return nil }
        var pathBytes = [CChar](repeating: 0, count: 4096)
        let count = proc_pidpath(pid, &pathBytes, UInt32(pathBytes.count))
        let path = count > 0 ? String(cString: pathBytes) : ""
        let executable = (path as NSString).lastPathComponent
        guard !["overseer-mixer", "overseer-audio", "coreaudiod"].contains(executable) else { return nil }
        let app = NSRunningApplication(processIdentifier: pid)
        let bundle = app?.bundleIdentifier ?? string(id, kAudioProcessPropertyBundleID) ?? ""
        guard !["local.overseer.mixer", "local.overseer.audio", "com.apple.CoreSpeech"].contains(bundle) else { return nil }
        let name = app?.localizedName ?? (executable.isEmpty ? bundle : executable)
        var display = name.isEmpty ? "Process \(pid)" : name
        var key = bundle.isEmpty ? "process:\(pid):\(id)" : bundle
        if let range = path.range(of: ".app/Contents/") {
            let root = String(path[..<range.lowerBound]) + ".app"
            if let identifier = Bundle(path: root)?.bundleIdentifier, identifier != bundle {
                key = identifier
                display = ((root as NSString).lastPathComponent as NSString).deletingPathExtension
            }
        }
        return PlayingProcess(object: id, pid: pid, bundle: bundle, name: name, key: key, displayName: display)
    }
}
