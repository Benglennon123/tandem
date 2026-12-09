"""Makes the NSS vectors in src/passwords/nss/mod.rs with Firefox's own NSS.

    python3 make-with-nss.py /Applications/Firefox.app/Contents/MacOS <new folder> <primary password or ''> <3des|aes> [site]

Loads libnss3 from the Firefox app, makes a fresh NSS database in the new folder and
encrypts three made-up logins, and a fourth for `site` if given. It starts no browser and touches no real profile. It
prints the key4.db rows the tests hold.
"""
import ctypes, sys, os, base64, json, sqlite3
from ctypes import c_void_p, c_char_p, c_int, c_uint, c_ulong, Structure, POINTER, byref
lib_dir, out, pin, mech = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
os.makedirs(out, exist_ok=True)
for dep in ["libmozglue.dylib", "libnss3.dylib"]:
    p = os.path.join(lib_dir, dep)
    if os.path.exists(p): lib = ctypes.CDLL(p, mode=ctypes.RTLD_GLOBAL)
nss = lib
class SECItem(Structure):
    _fields_ = [("type", c_uint), ("data", c_void_p), ("len", c_uint)]
nss.NSS_InitReadWrite.argtypes = [c_char_p]; nss.NSS_InitReadWrite.restype = c_int
nss.PK11_GetInternalKeySlot.restype = c_void_p
nss.PK11_InitPin.argtypes = [c_void_p, c_char_p, c_char_p]
nss.PK11_Authenticate.argtypes = [c_void_p, c_int, c_void_p]
nss.PORT_GetError.restype = c_int
assert nss.NSS_InitReadWrite(("sql:" + out).encode()) == 0, nss.PORT_GetError()
slot = nss.PK11_GetInternalKeySlot()
assert nss.PK11_InitPin(slot, b"", pin.encode()) == 0, nss.PORT_GetError()
if pin:
    nss.PK11_CheckUserPassword.argtypes = [c_void_p, c_char_p]
    assert nss.PK11_CheckUserPassword(slot, pin.encode()) == 0
else:
    assert nss.PK11_Authenticate(slot, 1, None) == 0, nss.PORT_GetError()
def enc(text):
    data = text.encode()
    buf = ctypes.create_string_buffer(data, len(data))
    src = SECItem(0, ctypes.cast(buf, c_void_p), len(data))
    keyid = SECItem(0, None, 0); res = SECItem(0, None, 0)
    f = nss.PK11SDR_EncryptWithMechanism
    f.argtypes = [c_void_p, POINTER(SECItem), c_ulong, POINTER(SECItem), POINTER(SECItem), c_void_p]
    rv = f(slot, byref(keyid), 0x1082 if mech == "aes" else 0x133, byref(src), byref(res), None)
    assert rv == 0, nss.PORT_GetError()
    return base64.b64encode(ctypes.string_at(res.data, res.len)).decode()
logins = [("https://example.com", "ada", "hunter2"), ("https://news.example.org", "", "correct horse battery staple"), ("https://münchen.example", "zoë", "pässwörd-✓")]
logins += [(site, "made-up-user", "made-up-password") for site in sys.argv[5:6]]
doc = {"nextId": len(logins) + 1, "logins": [
    {"id": i + 1, "hostname": h, "httpRealm": None, "formSubmitURL": h, "usernameField": "u", "passwordField": "p",
     "encryptedUsername": enc(u), "encryptedPassword": enc(p), "guid": "{%d}" % i, "encType": 1,
     "timeCreated": 1, "timeLastUsed": 10 - i, "timePasswordChanged": 1, "timesUsed": 1}
    for i, (h, u, p) in enumerate(logins)]}
json.dump(doc, open(os.path.join(out, "logins.json"), "w"))
nss.NSS_Shutdown()
db = sqlite3.connect(os.path.join(out, "key4.db"))
salt, check = db.execute("select item1, item2 from metaData where id = 'password'").fetchone()
key, key_id = db.execute("select a11, a102 from nssPrivate").fetchone()
print("salt", salt.hex()); print("check", check.hex()); print("key", key.hex()); print("key id", key_id.hex())
for login in doc["logins"]:
    print(login["hostname"], login["encryptedUsername"], login["encryptedPassword"])
