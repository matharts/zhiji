import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { generateKeyPairSync, sign } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import test from 'node:test';
import { manifest, mirrorPlan, packagedFilename, targetInfo, verifySignature } from '../tools/release/updates.ts';

test('三端及两种桌面架构使用同一目标协议', () => {
  for (const [platform, system, format] of [['darwin', 'macos', 'app'], ['win32', 'windows', 'nsis'], ['linux', 'linux', 'appimage']]) {
    for (const [arch, targetArch] of [['arm64', 'aarch64'], ['x64', 'x86_64']]) {
      assert.deepEqual(targetInfo(platform, arch), { target: `${system}-${targetArch}`, format });
    }
  }
});

test('选择四个发布目标对应的本次打包文件名', () => {
  assert.equal(packagedFilename('1.2.3', 'macos-aarch64'), '知几.app');
  assert.equal(packagedFilename('1.2.3', 'macos-x86_64'), '知几.app');
  assert.equal(packagedFilename('1.2.3', 'windows-x86_64'), 'zhiji_1.2.3_x64-setup.exe');
  assert.equal(packagedFilename('1.2.3', 'linux-x86_64'), 'zhiji_1.2.3_x86_64.AppImage');
  assert.equal(packagedFilename('1.2.3', 'windows-i686'), 'zhiji_1.2.3_x86-setup.exe');
  assert.equal(packagedFilename('1.2.3', 'windows-aarch64'), 'zhiji_1.2.3_arm64-setup.exe');
});

test('macOS 打包版本不符时在调用签名器前停止', { skip: process.platform !== 'darwin' }, t => {
  const directory = realpathSync(mkdtempSync(join(tmpdir(), 'zhiji-prepare-test-')));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const file of ['tools/cli.ts', 'tools/release/updates.ts'] as const) {
    const destination = join(directory, file);
    mkdirSync(dirname(destination), { recursive: true });
    copyFileSync(new URL(`../${file}`, import.meta.url), destination);
  }
  writeFileSync(join(directory, 'Cargo.toml'), '[package]\nname = "zhiji"\nversion = "1.2.3"\n');
  const keyFile = join(directory, 'packaging/updates/public-key.txt');
  mkdirSync(dirname(keyFile), { recursive: true });
  writeFileSync(keyFile, 'fixture');

  // 用临时签名器记录实际交给签名的产物，无需发布私钥。
  const bin = join(directory, 'bin');
  const signerTrace = join(directory, 'signer-path');
  mkdirSync(bin);
  writeFileSync(join(bin, 'cargo'), '#!/bin/sh\nprintf "%s" "$4" > "$ZHIJI_SIGNER_TRACE"\nexit 1\n', { mode: 0o755 });
  const env = {
    ...process.env,
    GITHUB_REF_NAME: 'v1.2.3',
    PATH: [bin, process.env.PATH].join(delimiter),
    CARGO_PACKAGER_SIGN_PRIVATE_KEY: 'fixture',
    CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD: '',
    ZHIJI_SIGNER_TRACE: signerTrace,
  };
  const script = join(directory, 'tools/release/updates.ts');

  /** 生成可通过 macOS 签名检查且内容仅为合成数据的应用包。 */
  function bundle(packageDirectory: string, version: string): void {
    const app = join(directory, packageDirectory, '知几.app');
    const contents = join(app, 'Contents');
    mkdirSync(join(contents, 'MacOS'), { recursive: true });
    writeFileSync(join(contents, 'MacOS/zhiji'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
    writeFileSync(join(contents, 'Info.plist'), `<plist version="1.0"><dict>
      <key>CFBundleExecutable</key><string>zhiji</string>
      <key>CFBundleIdentifier</key><string>com.matharts.zhiji</string>
      <key>CFBundleShortVersionString</key><string>${version}</string>
      <key>CFBundlePackageType</key><string>APPL</string>
    </dict></plist>`);
    const signed = spawnSync('/usr/bin/codesign', ['--force', '--sign', '-', app], { encoding: 'utf8' });
    assert.equal(signed.status, 0, signed.stderr);
  }

  bundle('target/release', '1.2.2');
  bundle('target/whitespace version', '1.2.3 ');
  bundle('target/current packages', '1.2.3');
  const noInput = spawnSync(process.execPath, [script, 'prepare'], { cwd: directory, env, encoding: 'utf8' });
  assert.equal(noInput.status, 1);
  assert.match(noInput.stderr, /prepare <打包目录>/);
  for (const [path, version] of [['target/release', '1.2.2'], ['target/whitespace version', '1.2.3 ']]) {
    const stale = spawnSync(process.execPath, [script, 'prepare', path], { cwd: directory, env, encoding: 'utf8' });
    assert.equal(stale.status, 1);
    assert.equal(stale.stderr.trim(), `macOS 安装包版本 "${version}" 与发布版本 1.2.3 不一致`);
  }
  assert.equal(existsSync(signerTrace), false);
  assert.equal(existsSync(join(directory, 'target/updates')), false);

  const current = spawnSync(process.execPath, [script, 'prepare', 'target/current packages'], { cwd: directory, env, encoding: 'utf8' });
  assert.equal(current.status, 1);
  assert.match(current.stderr, /签名工具执行失败/);
  const { target } = targetInfo();
  assert.equal(readFileSync(signerTrace, 'utf8'), join(directory, 'target/updates', `zhiji-1.2.3-${target}.app.tar.gz`));
});

test('更新元数据将版本、目标、格式和资产限制到本项目', () => {
  const release = manifest({ version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10 });
  assert.equal(release.url, 'https://github.com/matharts/zhiji/releases/download/v1.2.3/zhiji.AppImage');
  assert.equal(release.size, 10);
  for (const patch of [{ version: '1.2.3-beta.1' }, { filename: '../app' }, { format: 'nsis' }, { size: 0 }, { size: 512 * 1024 * 1024 }, { target: 'other' }, { signature: '' }]) {
    assert.throws(() => manifest({ version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10, ...patch }));
  }
});

test('签名校验拒绝缺失、损坏及非 Minisign 输入', () => {
  assert.equal(verifySignature(Buffer.from('update'), '', ''), false);
  assert.equal(verifySignature(Buffer.from('update'), 'not-a-signature', 'not-a-key'), false);
});

test('更新清单保留多行更新说明，并兼容没有说明的发布', () => {
  const input = { version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10 };
  const notes = '修复缩放后保存草稿的问题。\n可调整向心标记的位置。';
  assert.equal(manifest({ ...input, notes: `\n${notes}\n` }).notes, notes);
  assert.equal('notes' in manifest({ ...input, notes: ' \n' }), false);
  assert.equal('notes' in manifest(input), false);
  assert.throws(() => manifest({ ...input, notes: '新'.repeat(1366) }), /更新说明超过 4 KiB/);
});

test('国内镜像先完整验签，拒绝混入损坏或其他版本的发布资产', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-mirror-test-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const header = Buffer.concat([Buffer.from('Ed'), Buffer.alloc(8, 1)]);
  const rawPublicKey = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);
  const key = Buffer.from(`untrusted comment: fixture\n${Buffer.concat([header, rawPublicKey]).toString('base64')}\n`).toString('base64');
  /** 使用测试密钥生成 cargo-packager 可读取的 Minisign 信封。 */
  function signed(bytes: Buffer): string {
    const signature = sign(null, bytes, privateKey);
    const trusted = sign(null, Buffer.concat([signature, Buffer.from('fixture')]), privateKey).toString('base64');
    return Buffer.from(`untrusted comment: fixture\n${Buffer.concat([header, signature]).toString('base64')}\ntrusted comment: fixture\n${trusted}\n`).toString('base64');
  }
  const targets = [
    targetInfo('darwin', 'arm64'), targetInfo('darwin', 'x64'),
    targetInfo('win32', 'x64'), targetInfo('linux', 'x64'),
  ];
  const assets = targets.map(({ target, format }) => {
    const filename = `zhiji-${target}.bin`;
    const manifestName = `latest-${target}.json`;
    const bytes = Buffer.from(filename);
    const payload = JSON.stringify(manifest({ version: '1.2.3', target, format, filename, signature: signed(bytes), size: bytes.length }));
    writeFileSync(join(directory, filename), bytes);
    writeFileSync(join(directory, manifestName), JSON.stringify({ payload, signature: signed(Buffer.from(payload)) }));
    return { filename, size: bytes.length, manifestName };
  });
  assert.deepEqual(mirrorPlan('v1.2.3', directory, key), { tag: 'v1.2.3', assets });
  assert.throws(() => mirrorPlan('v1.2.4', directory, key), /版本或目标不匹配/);
  writeFileSync(join(directory, assets[0].filename), Buffer.alloc(assets[0].size));
  assert.throws(() => mirrorPlan('v1.2.3', directory, key), /验签失败/);
});
