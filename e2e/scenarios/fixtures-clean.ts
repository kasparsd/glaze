import { check, type Scenario } from '../lib/harness.ts';
import { checkDir, secretProblems } from '../fixtures/check-secrets.ts';
import { fixturesDir } from '../lib/shapes.ts';

const scenario: Scenario = {
  name: 'fixtures-clean',
  about: 'the committed official-shape fixtures hold only shapes: no token, key, email, id or password value; the check itself catches planted values',
  source: 'e2e/fixtures/official/*.json (made from wine-20261210, wine-machine2, wine-machine3, wine3 by e2e/fixtures/make-fixtures.sh)',
  async run() {
    for (const r of checkDir(fixturesDir)) check(r.problems.length === 0, `fixture ${r.file} holds no secret-looking value`, r.problems.join('\n'));
    const plant = (v: string): string[] => secretProblems(JSON.stringify({ body: { json: { field: v } } }));
    const planted: Array<[string, string]> = [
      ['an email', 'someone@example.com'],
      ['a hex id', '0123456789abcdef0123456789abcdef01234567'],
      ['a PEM key', '-----BEGIN PRIVATE KEY-----'],
      ['a long token', 'ct_1_abcdefghijklmnopqrstuvwxyz0123456789ABCD'],
      ['a base64 blob', 'QWxhZGRpbjpvcGVuIHNlc2FtZSBhbmQgbW9yZSBhbmQgbW9yZQ=='],
      ['a timestamp-sized number', '20261211123456789'],
    ];
    for (const [what, v] of planted) check(plant(v).length > 0, `the secret check catches ${what}`);
    check(plant('hex40').length === 0 && plant('enum:mac').length === 0 && plant('digits14').length === 0, 'the secret check lets format tokens through');
  },
};
export default scenario;
