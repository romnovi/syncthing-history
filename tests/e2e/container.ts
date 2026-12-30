import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const TOOL = process.env.CONTAINER_TOOL ?? 'docker';
const tool = (...args: string[]) => execFileSync(TOOL, args, { encoding: 'utf8' }).trim();

/** For the tests, with all folders of the sample data. */
export default () => start('--all');

/** Starts the image the way the docs recommend, and removes it afterwards. */
export async function start(...options: string[]) {
  const data = mkdtempSync(join(tmpdir(), 'sth-e2e-'));
  execFileSync('node', [join(import.meta.dirname, '../fixtures/make.mjs'), data, ...options], {
    env: { ...process.env, TZ: 'UTC' },
  });
  const id = tool(
    ...['run', '--detach', '--rm', '--read-only', '--cap-drop=ALL', '--env=SCAN_DIRS=/data', '--env=TZ=UTC'],
    ...[`--volume=${data}:/data:ro`, `--user=${process.getuid!()}:${process.getgid!()}`],
    ...['--publish=127.0.0.1::8080', process.env.IMAGE ?? 'syncthing-history:latest'],
  );
  const stop = () => {
    tool('stop', '--time=2', id);
    rmSync(data, { recursive: true });
  };
  process.env.BASE_URL = `http://${tool('port', id, '8080').split('\n')[0]}`;
  for (let i = 0; i < 50; i++) {
    const info = await fetch(`${process.env.BASE_URL}/api/status`).then((r) => r.json(), () => null);
    if (info?.scanned) return stop;
    await new Promise((done) => setTimeout(done, 100));
  }
  stop();
  throw new Error('the container did not become ready');
}
