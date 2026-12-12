import CoreAudio
import Darwin
import Synchronization

// Only target and progress cross threads. The callback owns all DSP state.
// No HAL queries, heap allocation, locks or logging on the render thread.
@available(macOS 15, *)
final class MixerRender: Sendable {
    let target: Atomic<UInt32>
    let progress = Atomic<UInt64>(0)
    private let tapIndex: Int
    private let channels: Int
    private let outputChannels: Int
    private let release: Float
    private let rampFrames: Int
    private nonisolated(unsafe) var previous: Float?
    private nonisolated(unsafe) var limiter: Float = 1

    init(percent: Int, tapIndex: Int, channels: Int, outputChannels: Int, rate: Double) {
        self.target = Atomic(UInt32(percent))
        self.tapIndex = tapIndex
        self.channels = channels
        self.outputChannels = outputChannels
        self.release = Float(1 - exp(-1 / (rate * 0.08)))
        self.rampFrames = max(1, Int(rate * 0.01))
    }

    static func gain(_ percent: UInt32) -> Float {
        let x = Float(min(200, percent)) / 100
        return x < 1 ? x * x : x
    }

    func process(_ input: UnsafePointer<AudioBufferList>, _ output: UnsafeMutablePointer<AudioBufferList>) {
        let inputs = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
        let outputs = UnsafeMutableAudioBufferListPointer(output)
        let goal = Self.gain(target.load(ordering: .relaxed))
        var frames = Int.max
        var width = 0
        for buffer in outputs {
            let stride = Int(buffer.mNumberChannels)
            if let data = buffer.mData, stride > 0 {
                memset(data, 0, Int(buffer.mDataByteSize))
                frames = min(frames, Int(buffer.mDataByteSize) / (4 * stride))
            } else {
                frames = 0
            }
            width += stride
        }
        // The aggregate appends our one stream after any hardware inputs.
        // Never search backwards for a substitute if the tap is missing.
        guard inputs.count == tapIndex + 1, width == outputChannels,
              Int(inputs[tapIndex].mNumberChannels) == channels,
              let data = inputs[tapIndex].mData else {
            previous = nil
            limiter = 1
            return
        }
        frames = min(frames, Int(inputs[tapIndex].mDataByteSize) / (4 * channels))
        guard frames > 0 else { previous = nil; return }
        defer { progress.wrappingAdd(1, ordering: .relaxed) }
        if goal == 0 {
            previous = 0
            limiter = 1
            return
        }

        let source = data.assumingMemoryBound(to: Float.self)
        let start = previous ?? goal
        let step = (goal - start) / Float(rampFrames)
        var current = start
        var reduction = limiter
        for frame in 0..<frames {
            current = frame + 1 >= rampFrames ? goal : current + step
            let offset = frame * channels
            // Link channels so a transient never shifts the stereo image.
            var peak: Float = 0
            for i in 0..<channels {
                peak = max(peak, abs(source[offset + i]))
            }
            let bound = peak * current
            reduction = min(reduction + (1 - reduction) * release, bound > 1 ? 1 / bound : 1)
            let scale = current * reduction
            var first = 0
            for buffer in outputs {
                let stride = Int(buffer.mNumberChannels)
                let dst = buffer.mData!.assumingMemoryBound(to: Float.self) + frame * stride
                if width == 1 && channels == 2 {
                    let mono = (source[offset] + source[offset + 1]) * 0.5
                    dst[0] = mono.isFinite ? mono * scale : 0
                } else {
                    for channel in 0..<stride where first + channel < channels {
                        let sample = source[offset + first + channel]
                        dst[channel] = sample.isFinite ? sample * scale : 0
                    }
                }
                first += stride
            }
        }
        previous = current
        limiter = reduction
    }
}
