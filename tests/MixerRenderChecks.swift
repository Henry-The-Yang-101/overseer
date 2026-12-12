import CoreAudio
import Synchronization

// Hostless render check. No system audio permission or hardware required.
@main
enum MixerRenderChecks {
    static func main() {
        guard #available(macOS 15, *) else { return }
        let inputs = AudioBufferList.allocate(maximumBuffers: 2)
        defer { free(inputs.unsafeMutablePointer) }
        let data = UnsafeMutablePointer<Float>.allocate(capacity: 8)
        defer { data.deallocate() }
        let dest = UnsafeMutablePointer<Float>.allocate(capacity: 6)
        defer { dest.deallocate() }
        data.initialize(repeating: 1, count: 8)
        data[4] = 0.75
        data[5] = 0.375
        data[6] = -0.5
        data[7] = 0.5
        // A hot microphone with the exact same shape as the tap comes first.
        inputs[0] = AudioBuffer(mNumberChannels: 2, mDataByteSize: 16, mData: data)
        inputs[1] = AudioBuffer(mNumberChannels: 2, mDataByteSize: 16, mData: data + 4)
        var output = AudioBufferList(mNumberBuffers: 1, mBuffers:
            AudioBuffer(mNumberChannels: 2, mDataByteSize: 24, mData: dest))
        func render(_ renderer: MixerRender) -> [Float] {
            dest.initialize(repeating: 1, count: 6)
            renderer.process(inputs.unsafeMutablePointer, &output)
            return Array(UnsafeBufferPointer(start: dest, count: 6))
        }
        let stereo = MixerRender(percent: 50, tapIndex: 1, channels: 2, outputChannels: 2, rate: 48000)
        precondition(render(stereo) == [0.1875, 0.09375, -0.125, 0.125, 0, 0])
        let boost = MixerRender(percent: 200, tapIndex: 1, channels: 2, outputChannels: 2, rate: 48000)
        let peaks = render(boost)
        precondition(peaks[0] == 1 && peaks[1] == 0.5 && peaks.allSatisfy { abs($0) <= 1 })
        stereo.target.store(0, ordering: .relaxed)
        precondition(render(stereo).allSatisfy { $0 == 0 })
        output.mBuffers.mNumberChannels = 1
        let mono = MixerRender(percent: 50, tapIndex: 1, channels: 2, outputChannels: 1, rate: 48000)
        precondition(render(mono) == [0.140625, 0, 0, 0, 0, 0])
        inputs[1].mData = nil
        precondition(render(mono).allSatisfy { $0 == 0 })
        precondition(mono.progress.load(ordering: .relaxed) == 1)
    }
}
