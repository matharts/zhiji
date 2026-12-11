const MODES = {
  resources: '校验内嵌资源、地点目录和源码约束',
  types: '检查开发工具和测试的 TypeScript 类型',
  website: '安装锁定依赖，运行官网单测、类型检查和构建',
  'website-browser': '在 Chromium 中验证官网构建产物，先运行 website',
  rust: '校验桌面资源，运行脚本回归、格式检查、Clippy、默认功能场景和全功能工作区测试',
  'rust-platform': '校验桌面资源，运行平台脚本、Clippy 和 Rust 测试',
  gpu: '使用图形适配器校验 PNG 输出和离屏视觉',
  native: '检查已打包的 macOS 应用，可选辅助功能、菜单、文档和文件打开场景',
  updates: '用客户端校验 target/updates 下生成的签名资产',
} as const;
export type VerifyMode = keyof typeof MODES;

export const NATIVE_SCENARIOS = ['accessibility', 'menu', 'documents', 'file-open'] as const;
const NATIVE_CHOICES = [...NATIVE_SCENARIOS, 'all'] as const;
export type NativeScenario = (typeof NATIVE_CHOICES)[number];

export type VerifyOptions =
  | { mode: Exclude<VerifyMode, 'native'>; offline: boolean }
  | { mode: 'native'; offline: boolean; appBundle?: string; nativeScenario?: NativeScenario };

export const USAGE = `Usage: node tools/verify.ts [--offline] [--app-bundle PATH] [--native-scenario SCENARIO] <${Object.keys(MODES).join('|')}>`;
export const HELP = [
  USAGE,
  '       node tools/verify.ts --help',
  '',
  ...Object.entries(MODES).map(([mode, detail]) => `  ${mode.padEnd(17)}${detail}`),
  '',
  '  --offline        使用缓存的依赖；website-browser 使用已安装的 Chromium',
  '  --app-bundle     指定 native 检查使用的 macOS .app 路径',
  `  --native-scenario  ${NATIVE_CHOICES.join(' | ')}，默认 accessibility`,
].join('\n');

/** 解析唯一模式及可选参数，未知参数或重复模式在开始检查前失败。 */
export function parseArguments(args: string[]): VerifyOptions {
  let mode: VerifyMode | undefined;
  let offline = false;
  let appBundle: string | undefined;
  let nativeScenario: NativeScenario | undefined;
  for (let index = 0; index < args.length; index++) {
    const arg = args[index];
    if (arg === '--offline') {
      offline = true;
    } else if (arg === '--app-bundle') {
      const value = args[index + 1];
      if (appBundle !== undefined || !value || value.startsWith('--')) throw Error(USAGE);
      appBundle = value;
      index++;
    } else if (arg === '--native-scenario') {
      const scenario = NATIVE_CHOICES.find(value => value === args[index + 1]);
      if (!scenario || nativeScenario) throw Error(USAGE);
      nativeScenario = scenario;
      index++;
    } else if (Object.hasOwn(MODES, arg)) {
      if (mode) throw Error(USAGE);
      mode = arg as VerifyMode;
    } else {
      throw Error(USAGE);
    }
  }
  if (mode === 'native') {
    return { mode, offline, ...(appBundle && { appBundle }), ...(nativeScenario && { nativeScenario }) };
  }
  if (!mode || appBundle || nativeScenario) throw Error(USAGE);
  return { mode, offline };
}
