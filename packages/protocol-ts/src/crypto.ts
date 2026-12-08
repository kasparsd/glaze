// crypto.ts — the end-to-end encryption primitives (architecture map §4),
// using Node's built-in crypto. Matches the emulator and the Swift client:
//   • AES-128-CBC per-file FEK
//   • FEK sealed with RSA-2048 OAEP(SHA-1)  → 256 bytes
//   • SHA-1 content hashing (wire-required)

import crypto from 'node:crypto';
import type { KeyObject } from 'node:crypto';

export function sha1Hex(data: Buffer): string {
  return crypto.createHash('sha1').update(data).digest('hex');
}

export function randomBytes(n: number): Buffer { return crypto.randomBytes(n); }

export function aesEncrypt(plaintext: Buffer, key: Buffer, iv: Buffer): Buffer {
  const c = crypto.createCipheriv('aes-128-cbc', key, iv);
  return Buffer.concat([c.update(plaintext), c.final()]);
}

export function aesDecrypt(ciphertext: Buffer, key: Buffer, iv: Buffer): Buffer {
  const d = crypto.createDecipheriv('aes-128-cbc', key, iv);
  return Buffer.concat([d.update(ciphertext), d.final()]);
}

export interface RSAKeyPair { publicKey: KeyObject; privateKey: KeyObject; }

export function generateRSAKeyPair(modulusLength = 2048): RSAKeyPair {
  return crypto.generateKeyPairSync('rsa', { modulusLength });
}

export function publicKeyPEM(pub: KeyObject): string {
  return pub.export({ type: 'spki', format: 'pem' }).toString();
}

export function privateKeyPEM(priv: KeyObject): string {
  return priv.export({ type: 'pkcs8', format: 'pem' }).toString();
}

export function loadPrivateKeyPEM(pem: string): KeyObject {
  return crypto.createPrivateKey(pem);
}
export function loadPublicKeyPEM(pem: string): KeyObject {
  return crypto.createPublicKey(pem);
}
/** Derive the public key from a private key object (for sealing on restore/backup). */
export function publicFromPrivate(priv: KeyObject): KeyObject {
  return crypto.createPublicKey(priv);
}

export function sealFEK(fek: Buffer, pub: KeyObject): Buffer {
  return crypto.publicEncrypt({ key: pub, padding: crypto.constants.RSA_PKCS1_OAEP_PADDING, oaepHash: 'sha1' }, fek);
}
export function unsealFEK(sealed: Buffer, priv: KeyObject): Buffer {
  return crypto.privateDecrypt({ key: priv, padding: crypto.constants.RSA_PKCS1_OAEP_PADDING, oaepHash: 'sha1' }, sealed);
}
