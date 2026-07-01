import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { execFile } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const projectRoot = path.resolve(__dirname);
const devDataRoot = path.join(projectRoot, "local-data", "ui-dev");
const staticDatabase = path.join(devDataRoot, "static-index.sqlite");
const saveDatabase = path.join(devDataRoot, "save-index.sqlite");
const devConfigPath = path.join(devDataRoot, "settings.json");

export default defineConfig({
  plugins: [react(), devCliApi()],
  clearScreen: false,
  server: {
    strictPort: true,
    port: 5173,
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: "es2020",
  },
});

function devCliApi() {
  return {
    name: "soulash-dev-cli-api",
    configureServer(server) {
      server.middlewares.use("/api/index_paths", async (request, response) => {
        try {
          const body = await readJsonBody(request);
          const gamePath = normalizeLocalPath(String(body.gamePath ?? ""));
          const savePath = normalizeLocalPath(String(body.savePath ?? ""));
          await mkdir(devDataRoot, { recursive: true });
          const staticIndex = await runCliJson([
            "index-core",
            "--game-path",
            gamePath,
            "--database",
            staticDatabase,
            "--include-mod-candidates",
            "--json",
          ]);
          const saveIndex = await runCliJson([
            "index-save",
            savePath,
            "--database",
            saveDatabase,
            "--stability-observations",
            "2",
            "--stability-interval-ms",
            "250",
            "--json",
          ]);
          const craftRules = await runCliJson(craftDatabaseArgs("explain-craft-rules"));
          const crafter = await runCliJson(craftDatabaseArgs("explain-crafter"));
          sendJson(response, 200, {
            static_index: staticIndex,
            save_index: saveIndex,
            craft_rules: craftRules,
            crafter,
            static_database: staticDatabase,
            save_database: saveDatabase,
          });
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/app_environment", async (_request, response) => {
        sendJson(response, 200, {
          mode: "browser-dev",
          static_database: staticDatabase,
          save_database: saveDatabase,
          config_path: devConfigPath,
        });
      });

      server.middlewares.use("/api/load_config", async (_request, response) => {
        try {
          const contents = await readFile(devConfigPath, "utf8").catch(() => "{}");
          sendJson(response, 200, JSON.parse(contents));
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/save_config", async (request, response) => {
        try {
          const body = await readJsonBody(request);
          await mkdir(devDataRoot, { recursive: true });
          await writeFile(devConfigPath, JSON.stringify(body.config ?? {}, null, 2));
          sendJson(response, 200, null);
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/list_saves_near", async (request, response) => {
        try {
          const body = await readJsonBody(request);
          const savePath = normalizeLocalPath(String(body.savePath ?? ""));
          const root = saveListingRoot(savePath);
          const report = await runCliJson(["list-saves", "--save-path", root, "--json"]);
          sendJson(response, 200, {
            root,
            entries: report.candidates ?? [],
          });
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/diagnose_craft", async (_request, response) => {
        try {
          const craftRules = await runCliJson(craftDatabaseArgs("explain-craft-rules"));
          const crafter = await runCliJson(craftDatabaseArgs("explain-crafter"));
          sendJson(response, 200, { craft_rules: craftRules, crafter });
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/search_craft", async (request, response) => {
        try {
          const body = await readJsonBody(request);
          const args = [
            "who-can-craft",
            "--static-database",
            staticDatabase,
            "--save-database",
            saveDatabase,
          ];
          if (body.onlyActionable) {
            args.push("--only-actionable");
          }
          args.push(String(body.query ?? ""), "--json");
          sendJson(response, 200, await runCliJson(args));
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/refresh_save", async (request, response) => {
        try {
          const body = await readJsonBody(request);
          const savePath = normalizeLocalPath(String(body.savePath ?? ""));
          const saveIndex = await runCliJson([
            "index-save",
            savePath,
            "--database",
            saveDatabase,
            "--stability-observations",
            "2",
            "--stability-interval-ms",
            "250",
            "--json",
          ]);
          const craftRules = await runCliJson(craftDatabaseArgs("explain-craft-rules"));
          const crafter = await runCliJson(craftDatabaseArgs("explain-crafter"));
          sendJson(response, 200, {
            save_index: saveIndex,
            craft_rules: craftRules,
            crafter,
            save_database: saveDatabase,
          });
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });

      server.middlewares.use("/api/list_craftables", async (_request, response) => {
        try {
          sendJson(response, 200, await runCliJson(["craftable-catalog", "--database", staticDatabase, "--json"]));
        } catch (error) {
          sendJson(response, 500, { error: errorMessage(error) });
        }
      });
    },
  };
}

function craftDatabaseArgs(command) {
  return [
    command,
    "--static-database",
    staticDatabase,
    "--save-database",
    saveDatabase,
    "--json",
  ];
}

async function runCliJson(args) {
  const { stdout, stderr } = await execFileAsync("cargo", ["run", "--quiet", "--", ...args], {
    cwd: projectRoot,
    maxBuffer: 100 * 1024 * 1024,
  });
  const text = stdout.trim();
  if (!text) {
    throw new Error(stderr.trim() || "El comando no devolvió JSON.");
  }
  return JSON.parse(text);
}

function normalizeLocalPath(value) {
  const trimmed = value.trim();
  const match = /^([a-zA-Z]):[\\/](.*)$/.exec(trimmed);
  if (!match) {
    return trimmed;
  }
  return `/mnt/${match[1].toLowerCase()}/${match[2].replaceAll("\\", "/")}`;
}

function saveListingRoot(value) {
  const normalized = normalizeLocalPath(value);
  if (path.basename(normalized).toLowerCase() === "saves") {
    return normalized;
  }
  return path.dirname(normalized);
}

function readJsonBody(request) {
  return new Promise((resolve, reject) => {
    let raw = "";
    request.on("data", (chunk) => {
      raw += chunk;
    });
    request.on("end", () => {
      try {
        resolve(raw ? JSON.parse(raw) : {});
      } catch (error) {
        reject(error);
      }
    });
    request.on("error", reject);
  });
}

function sendJson(response, status, body) {
  response.statusCode = status;
  response.setHeader("Content-Type", "application/json");
  response.end(JSON.stringify(body));
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}
