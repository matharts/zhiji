import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { root, run } from './context.ts';

/** 使用 tools 安装的 TypeScript 严格检查工具和测试，不生成文件。 */
export function verifyTypes(): void {
  const tsc = join(root, 'tools/node_modules/typescript/bin/tsc');
  if (!existsSync(tsc)) throw Error('Missing TypeScript tooling. Run mise exec -- pnpm --dir tools install --frozen-lockfile');
  run([process.execPath, tsc, '-p', 'tools/tsconfig.json'], process.env);
  console.log('Desktop TypeScript checks passed.');
}
