"""Makes the pre-Firefox 72 vector in src/passwords/nss/mod.rs: NSS's SHA-1 key
derivation and 3DES, with Python's hashlib and hmac and the openssl command.

    python3 make-pre-72.py

No current NSS writes this form, so it follows NSS's scheme by hand.
"""
import hashlib, hmac, subprocess, base64
def des3(key, iv, data):
    return subprocess.run(["openssl", "enc", "-des-ede3-cbc", "-K", key.hex(), "-iv", iv.hex()], input=data, capture_output=True, check=True).stdout
def tlv(tag, body):
    n = len(body); l = bytes([n]) if n < 0x80 else bytes([0x81, n])
    return bytes([tag]) + l + body
OID = bytes.fromhex("2a864886f70d010c050103")
def wrap(global_salt, password, entry_salt, plain):
    hp = hashlib.sha1(global_salt + password).digest()
    pes = entry_salt + b"\0" * (20 - len(entry_salt))
    chp = hashlib.sha1(hp + entry_salt).digest()
    k1 = hmac.new(chp, pes + entry_salt, hashlib.sha1).digest()
    tk = hmac.new(chp, pes, hashlib.sha1).digest()
    k2 = hmac.new(chp, tk + entry_salt, hashlib.sha1).digest()
    k = k1 + k2
    ct = des3(k[:24], k[-8:], plain)
    return tlv(0x30, tlv(0x30, tlv(0x06, OID) + tlv(0x30, tlv(0x04, entry_salt) + tlv(0x02, b"\x01"))) + tlv(0x04, ct))
gs = bytes(range(0x10, 0x24)); key = bytes(range(0x41, 0x59)); kid = bytes.fromhex("f8" + "00" * 14 + "01")
print("salt", gs.hex())
print("check", wrap(gs, b"", bytes(range(0x60, 0x74)), b"password-check").hex())
print("a11", wrap(gs, b"", bytes(range(0x80, 0x94)), key).hex())
def sdr(text, iv):
    ct = des3(key, iv, text.encode())
    return base64.b64encode(tlv(0x30, tlv(0x04, kid) + tlv(0x30, tlv(0x06, bytes.fromhex("2a864886f70d0307")) + tlv(0x04, iv)) + tlv(0x04, ct))).decode()
print("user", sdr("grace", bytes(range(1, 9)))); print("pass", sdr("old-profile-secret", bytes(range(9, 17))))
