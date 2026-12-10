#if canImport(UIKit) && canImport(AVFoundation)
import AVFoundation
import SwiftUI
import UIKit

public struct QRScannerView: UIViewControllerRepresentable {
    public let onScanned: @MainActor (String) -> Bool

    public init(onScanned: @escaping @MainActor (String) -> Bool) {
        self.onScanned = onScanned
    }

    public func makeUIViewController(context: Context) -> ScannerController {
        let vc = ScannerController()
        vc.onScanned = onScanned
        return vc
    }

    public func updateUIViewController(_ uiViewController: ScannerController, context: Context) {}

    public final class ScannerController: UIViewController {
        var onScanned: (@MainActor (String) -> Bool)?
        private let captureQueue = DispatchQueue(label: "com.heavenlytalisman.pcbridge.qr")
        private nonisolated(unsafe) let session = AVCaptureSession()
        private var previewLayer: AVCaptureVideoPreviewLayer?
        private var metadataDelegate: MetadataDelegate?
        private var didAccept = false
        private let errorLabel = UILabel()

        public override func viewDidLoad() {
            super.viewDidLoad()
            view.backgroundColor = .black

            guard let device = AVCaptureDevice.default(for: .video),
                  let input = try? AVCaptureDeviceInput(device: device),
                  session.canAddInput(input) else { return }
            session.addInput(input)

            let output = AVCaptureMetadataOutput()
            guard session.canAddOutput(output) else { return }
            session.addOutput(output)

            let delegate = MetadataDelegate { [weak self] value in
                Task { @MainActor [weak self] in
                    self?.handleCandidate(value)
                }
            }
            self.metadataDelegate = delegate
            output.setMetadataObjectsDelegate(delegate, queue: .main)
            output.metadataObjectTypes = [.qr]

            let layer = AVCaptureVideoPreviewLayer(session: session)
            layer.videoGravity = .resizeAspectFill
            layer.frame = view.layer.bounds
            view.layer.addSublayer(layer)
            previewLayer = layer

            errorLabel.textColor = .white
            errorLabel.backgroundColor = UIColor.systemRed.withAlphaComponent(0.85)
            errorLabel.textAlignment = .center
            errorLabel.font = .preferredFont(forTextStyle: .subheadline)
            errorLabel.layer.cornerRadius = 10
            errorLabel.clipsToBounds = true
            errorLabel.isHidden = true
            errorLabel.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(errorLabel)
            NSLayoutConstraint.activate([
                errorLabel.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -24),
                errorLabel.centerXAnchor.constraint(equalTo: view.centerXAnchor),
                errorLabel.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor, constant: -32),
                errorLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 36)
            ])

            let sessionRef = session
            captureQueue.async {
                sessionRef.startRunning()
            }
        }

        public override func viewDidLayoutSubviews() {
            super.viewDidLayoutSubviews()
            previewLayer?.frame = view.layer.bounds
        }

        public override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            let sessionRef = session
            captureQueue.async {
                if sessionRef.isRunning {
                    sessionRef.stopRunning()
                }
            }
        }

        private func handleCandidate(_ value: String) {
            guard !didAccept else { return }
            if onScanned?(value) == true {
                didAccept = true
                let sessionRef = session
                captureQueue.async {
                    sessionRef.stopRunning()
                }
            } else {
                errorLabel.text = "  Not a PCBridge QR code — try again  "
                errorLabel.isHidden = false
            }
        }
    }

    private final class MetadataDelegate: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
        private let onValue: @Sendable (String) -> Void

        init(onValue: @escaping @Sendable (String) -> Void) {
            self.onValue = onValue
        }

        nonisolated func metadataOutput(
            _ output: AVCaptureMetadataOutput,
            didOutput metadataObjects: [AVMetadataObject],
            from connection: AVCaptureConnection
        ) {
            guard let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
                  let value = obj.stringValue else { return }
            onValue(value)
        }
    }
}
#endif
