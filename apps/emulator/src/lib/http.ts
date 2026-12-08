// http.ts — small response helpers shared by the live routes.

import type { Request, Response } from 'express';

/** The URL clients should use to reach this server (override behind a reverse proxy). */
export function publicUrl(req: Request): string {
  return (process.env.BZ_PUBLIC_URL || `${req.protocol}://${req.get('host')}`).replace(/\/+$/, '');
}

export function b2Error(res: Response, status: number, code: string, message: string): void {
  res.status(status).json({ status, code, message });
}
