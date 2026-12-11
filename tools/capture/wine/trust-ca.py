"""Write a .reg that adds a DER certificate to Wine's HKLM ROOT store (blob = property 0x20)."""
import hashlib, struct, sys
import ssl
raw = open(sys.argv[1], "rb").read()
# mitmproxy writes PEM text even to the .cer file; the registry blob needs DER.
der = ssl.PEM_cert_to_DER_cert(raw.decode()) if raw.lstrip().startswith(b"-----BEGIN") else raw
thumb = hashlib.sha1(der).hexdigest().upper()
blob = struct.pack("<III", 0x20, 1, len(der)) + der
hexs = ",".join(f"{b:02x}" for b in blob)
open(sys.argv[2], "w").write(
    "Windows Registry Editor Version 5.00\n\n"
    f"[HKEY_LOCAL_MACHINE\\Software\\Microsoft\\SystemCertificates\\ROOT\\Certificates\\{thumb}]\n"
    f'"Blob"=hex:{hexs}\n'
)
