// The payment provider interface. The license logic never sees a provider's own objects, so a
// second provider (Polar, roadmap L5) is one more file like stripe.ts.
import type { PlanInfo } from './plans.ts';
import type { Plan } from './token.ts';

export type ProviderName = 'stripe' | 'polar';

export type NormalizedEvent =
  | {
      kind: 'paid';
      /** Unique per provider; used to skip redelivered webhooks. */
      eventId: string;
      subscriptionRef: string;
      customerRef: string;
      email: string;
      displayName: string;
      /** Plan id from PLANS. */
      plan: Plan;
      /** End of the paid period, YYYY-MM-DD (UTC). */
      paidThrough: string;
    }
  | { kind: 'ended'; eventId: string; subscriptionRef: string };

export interface PaymentProvider {
  readonly name: ProviderName;
  /** A checkout page for one plan. The buyer returns to /thanks. */
  checkoutUrl(plan: PlanInfo): Promise<string>;
  /** Verifies the signature and returns what the event means for licenses (often nothing). */
  parseWebhook(request: Request): Promise<NormalizedEvent[]>;
  /** The completed checkout behind a /thanks visit, if it is paid. */
  lookupCheckout(params: URLSearchParams): Promise<Extract<NormalizedEvent, { kind: 'paid' }> | null>;
  /** The provider's customer portal for one customer. */
  portalUrl(customerRef: string): Promise<string>;
}

export class WebhookSignatureError extends Error {}
