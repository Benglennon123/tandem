// Checks a Sparkle EdDSA signature with the public key alone, as a copy of tandem does
// before it installs an update. sign_update --verify needs the private key, which only
// the release Mac holds. Used by scripts/release/release-check.py.
//
//   swift scripts/release/ed25519-verify.swift <public key base64> <file> <signature base64>...
//
// Prints one line per signature, "ok" or "bad", in order. Exits 1 if any is bad.
import CryptoKit
import Foundation

let args = CommandLine.arguments
guard args.count >= 4,
  let keyData = Data(base64Encoded: args[1]),
  let key = try? Curve25519.Signing.PublicKey(rawRepresentation: keyData),
  let file = FileManager.default.contents(atPath: args[2])
else {
  FileHandle.standardError.write("usage: ed25519-verify.swift <key> <file> <signature>...\n".data(using: .utf8)!)
  exit(2)
}
var allOk = true
for sig in args[3...] {
  let ok = Data(base64Encoded: sig).map { key.isValidSignature($0, for: file) } ?? false
  print(ok ? "ok" : "bad")
  allOk = allOk && ok
}
exit(allOk ? 0 : 1)
