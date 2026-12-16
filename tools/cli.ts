/** 统一命令入口的错误输出和退出码，避免每个脚本重复同一段样板。 */
export function runCli(main: () => void | Promise<void>, isMain: boolean): void {
  if (!isMain) return;
  const fail = (error: unknown) => {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  };
  try {
    const result = main();
    if (result && typeof result.then === 'function') result.catch(fail);
  } catch (error) {
    fail(error);
  }
}
