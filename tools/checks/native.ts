import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { NATIVE_SCENARIOS, type NativeScenario } from './arguments.ts';
import { root, run } from './context.ts';

/** 顺序运行 macOS 已打包应用的前台探针，避免多个场景争抢键盘焦点。 */
export function verifyNative(
  env: NodeJS.ProcessEnv,
  temporary: string,
  appBundle?: string,
  scenario: NativeScenario = 'accessibility',
): void {
  if (process.platform !== 'darwin') throw Error('Native macOS checks require macOS');
  const bundle = resolve(appBundle ?? join(root, 'target/release/知几.app'));
  const bundleExecutable = run(['plutil', '-extract', 'CFBundleExecutable', 'raw', '-o', '-', join(bundle, 'Contents/Info.plist')], env).trim();
  if (!bundleExecutable || basename(bundleExecutable) !== bundleExecutable || bundleExecutable === '.' || bundleExecutable === '..') {
    throw Error(`Invalid CFBundleExecutable: ${bundle}`);
  }
  const executable = join(bundle, 'Contents/MacOS', bundleExecutable);
  if (!existsSync(executable)) throw Error(`Missing bundle executable: ${executable}`);

  const selected = scenario === 'all' ? NATIVE_SCENARIOS : [scenario];
  const launcher = join(root, 'tests/macos_test_application.swift');
  for (const name of selected) {
    const probe = `macos_${name.replace('-', '_')}`;
    const binary = join(temporary, probe);
    let source = join(root, 'tests', `${probe}.swift`);
    const swiftFlags = ['-swift-version', '6', '-default-isolation', 'MainActor'];
    if (name === 'accessibility') {
      // Swift 把多文件编译的顶层脚本入口识别为 main.swift。
      const main = join(temporary, 'main.swift');
      writeFileSync(main, readFileSync(source));
      source = main;
      swiftFlags.push('-D', 'ZHIJI_NATIVE_BUNDLE');
    }
    run(['swiftc', ...swiftFlags, launcher, source, '-o', binary], env);
    const args = [binary, executable];
    if (name === 'file-open') args.push(join(root, 'tests/fixtures/draft/v4-before-validation.ziwei'));
    run(args, env);
  }
  console.log(`Desktop native macOS checks passed: ${selected.join(', ')}.`);
}
