import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';

const directory = await mkdtemp(join(tmpdir(), 'crewbit-contracts-'));
try {
  const output = join(directory, 'generated.ts');
  execFileSync(process.execPath, ['node_modules/openapi-typescript/bin/cli.js', '../contracts/openapi.json', '-o', output], { stdio: 'inherit' });
  const [expected, actual] = await Promise.all([
    readFile(output, 'utf8'), readFile('src/lib/api/generated.ts', 'utf8'),
  ]);
  if (expected !== actual) throw new Error('OpenAPI types drifted. Run npm run contracts:generate.');
  console.log('OpenAPI TypeScript types match.');
} finally {
  await rm(directory, { recursive: true, force: true });
}
