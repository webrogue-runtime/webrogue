import { build } from "esbuild";
import { cp, mkdir, readdir, readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const [entry, outfile] = process.argv.slice(2);
if (entry === undefined || outfile === undefined) {
  console.error("usage: node bundle.mjs <entry> <outfile>");
  process.exit(1);
}

await build({
  entryPoints: [entry],
  bundle: true,
  format: "esm",
  target: "es2022",
  platform: "browser",
  external: ["node:fs/promises"],
  outfile,
  plugins: [
    {
      name: "jco-vendor-urls",
      setup(build) {
        build.onLoad(
          {
            filter:
              /[\\/]@bytecodealliance[\\/]jco-transpile[\\/]dist[\\/](component|wasm-tools-component)\.js$/,
          },
          async (args) => {
            const source = await readFile(args.path, "utf8");
            let count = 0;
            const contents = source.replace(
              /new URL\((['"])\.\.\/vendor\//g,
              (_match, quote) => {
                count += 1;
                return `new URL(${quote}./`;
              },
            );
            if (count === 0) {
              throw new Error(
                `${args.path} no longer references vendor modules relative to dist; update the bundle plugin`,
              );
            }
            return { contents, loader: "js" };
          },
        );
      },
    },
  ],
});

const root = dirname(fileURLToPath(import.meta.url));
const jcoVendor = join(
  root,
  "node_modules",
  "@bytecodealliance",
  "jco-transpile",
  "vendor",
);
const outDir = dirname(outfile);
await mkdir(outDir, { recursive: true });
for (const name of await readdir(jcoVendor)) {
  if (name.endsWith(".wasm")) {
    await cp(join(jcoVendor, name), join(outDir, name));
  }
}
