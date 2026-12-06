import { runCli } from '../../tools/cli.ts';
import { websiteDeploymentManifest } from '../../tools/release/verify-website.ts';

/** 输出以 NUL 隔开的 COS 对象键和源文件，供发布步骤逐个上传。 */
function main(): void {
  const [directory, ...extra] = process.argv.slice(2);
  if (!directory || extra.length) throw Error('Usage: node website/scripts/deployment-aliases.ts <dist>');
  for (const { path, canonical, file } of websiteDeploymentManifest(directory)) {
    if (path === canonical.slice(0, -1)) {
      process.stdout.write(`${decodeURIComponent(path.slice(1))}\0${file}\0`);
    }
  }
}

runCli(main, import.meta.main);
