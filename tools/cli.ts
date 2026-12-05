/** 统一命令入口的错误输出和退出码，避免每个脚本重复同一段样板。 */
export function runCli(main: () => void, isMain: boolean): void {
  if (!isMain) return;
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
