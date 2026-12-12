declare namespace Cloudflare {
  interface Env {
    TEST_MIGRATIONS: import('cloudflare:test').D1Migration[];
    LICENSE_SIGNING_KEY: string;
    STRIPE_KEY: string;
    STRIPE_WEBHOOK_SECRET: string;
  }
}
