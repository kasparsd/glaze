import { cloudflareTest, readD1Migrations } from '@cloudflare/vitest-plugin';
import { defineConfig } from 'vitest/config';

// Test-only key: RFC 8032 test 1, the same key as conformance/license/v1.json ("test").
const TEST_SIGNING_KEY = '{"kty":"OKP","crv":"Ed25519","d":"nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A","x":"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo","kid":"test"}';

export default defineConfig(async () => ({
  plugins: [
    cloudflareTest({
      wrangler: { configPath: './wrangler.jsonc' },
      miniflare: {
        bindings: {
          TEST_MIGRATIONS: await readD1Migrations('./migrations'),
          LICENSE_SIGNING_KEY: TEST_SIGNING_KEY,
          LICENSE_PUBLIC_KEYS: '{"test":"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"}',
          STRIPE_KEY: 'sk_test_glaze',
          STRIPE_WEBHOOK_SECRET: 'whsec_glaze_test',
          PRODUCTS: {
            backups: { name: 'Glaze', url_scheme: 'glaze' },
            passwords: { name: 'Psss Passwords', url_scheme: 'psss-passwords' },
          },
          PLANS: {
            personal: { name: 'Personal', seats: 1, products: ['backups'], stripe_price: 'price_personal' },
            family: { name: 'Family', seats: 6, products: ['backups'], stripe_price: 'price_family' },
            everything: { name: 'Everything', seats: 6, products: ['*'], stripe_price: 'price_everything' },
          },
          PUBLIC_URL: 'https://licenses.test',
          SITE_URL: 'https://psss.test',
        },
      },
    }),
  ],
  test: { include: ['test/**/*.test.ts'], setupFiles: ['./test/setup.ts'] },
}));
