#!/usr/bin/env node
/**
 * Zero-dependency deterministic CycloneDX 1.5 SBOM generator for
 * ZeroLog Native Music Player (MIT License).
 *
 * Parses:
 *   - Cargo.toml + Cargo.lock (Rust workspace & crates.io dependencies)
 *   - web/package.json + web/package-lock.json (Companion web app dependencies)
 *
 * Emits:
 *   - sbom/sbom.cdx.json (deterministic CycloneDX 1.5 JSON)
 *
 * Usage:
 *   node sbom/generate-sbom.mjs [--root <dir>] [--output <path>] [--strict] [--timestamp <iso>]
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const GENERATOR_NAME = 'zerolog-sbom-generator';
const GENERATOR_VERSION = '1.0.0';

/**
 * Deterministic code-point string comparison (locale-independent).
 * @param {string} a
 * @param {string} b
 * @returns {number}
 */
function compareCodePoints(a, b) {
  if (a < b) return -1;
  if (a > b) return 1;
  return 0;
}

/**
 * Encode a single PURL path segment per Package URL specification.
 * @param {string} segment
 * @returns {string}
 */
function encodePurlSegment(segment) {
  return encodeURIComponent(segment).replace(/[!'()*]/g, (c) =>
    `%${c.charCodeAt(0).toString(16).toUpperCase()}`
  );
}

/**
 * Build a Cargo Package URL.
 * @param {string} name
 * @param {string} version
 * @param {string | undefined} source
 * @returns {string}
 */
export function buildCargoPurl(name, version, source) {
  const base = `pkg:cargo/${encodePurlSegment(name)}@${encodePurlSegment(version)}`;
  if (source && source.startsWith('git+')) {
    const vcsUrl = source.slice(4);
    return `${base}?vcs_url=${encodeURIComponent(vcsUrl)}`;
  }
  return base;
}

/**
 * Build an npm Package URL (handling scoped packages such as @types/react).
 * @param {string} name
 * @param {string} version
 * @returns {string}
 */
export function buildNpmPurl(name, version) {
  if (name.startsWith('@') && name.includes('/')) {
    const slashIdx = name.indexOf('/');
    const scope = name.slice(0, slashIdx); // includes leading '@'
    const pkg = name.slice(slashIdx + 1);
    return `pkg:npm/${encodePurlSegment(scope)}/${encodePurlSegment(pkg)}@${encodePurlSegment(version)}`;
  }
  return `pkg:npm/${encodePurlSegment(name)}@${encodePurlSegment(version)}`;
}

/**
 * Parse a CycloneDX license field from an SPDX string or expression.
 * @param {string | undefined} licenseStr
 * @returns {Array<Record<string, unknown>> | undefined}
 */
function formatCycloneDxLicenses(licenseStr) {
  if (!licenseStr || typeof licenseStr !== 'string') return undefined;
  const trimmed = licenseStr.trim();
  if (!trimmed) return undefined;
  if (/\s+(OR|AND|WITH)\s+/.test(trimmed) || trimmed.includes('(')) {
    return [{ expression: trimmed }];
  }
  return [{ license: { id: trimmed } }];
}

/**
 * Parse SRI integrity strings ("sha512-..." / "sha256-...") into CycloneDX hashes.
 * @param {string | undefined} integrity
 * @returns {Array<{ alg: string, content: string }>}
 */
export function parseSriIntegrity(integrity) {
  if (!integrity || typeof integrity !== 'string') return [];
  const algMap = {
    sha512: 'SHA-512',
    sha384: 'SHA-384',
    sha256: 'SHA-256',
    sha1: 'SHA-1',
  };
  const hashes = [];
  for (const token of integrity.trim().split(/\s+/)) {
    const dash = token.indexOf('-');
    if (dash <= 0) continue;
    const prefix = token.slice(0, dash).toLowerCase();
    const b64 = token.slice(dash + 1);
    const alg = algMap[prefix];
    if (!alg || !b64) continue;
    try {
      const hex = Buffer.from(b64, 'base64').toString('hex');
      if (hex.length > 0) {
        hashes.push({ alg, content: hex });
      }
    } catch {
      // Ignore malformed integrity token
    }
  }
  hashes.sort((a, b) => compareCodePoints(a.alg, b.alg) || compareCodePoints(a.content, b.content));
  return hashes;
}

/**
 * Strip inline TOML comments outside double-quoted strings.
 * @param {string} line
 * @returns {string}
 */
function stripTomlComment(line) {
  let inQuotes = false;
  let escaped = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === '\\' && inQuotes) {
      escaped = true;
      continue;
    }
    if (ch === '"') {
      inQuotes = !inQuotes;
      continue;
    }
    if (ch === '#' && !inQuotes) {
      return line.slice(0, i);
    }
  }
  return line;
}

/**
 * Unescape a TOML double-quoted string literal.
 * @param {string} raw
 * @returns {string}
 */
function unescapeTomlString(raw) {
  try {
    return JSON.parse(raw);
  } catch {
    return raw.slice(1, -1);
  }
}

/**
 * Extract all double-quoted strings from a TOML array snippet.
 * @param {string} text
 * @returns {string[]}
 */
function extractTomlStringArray(text) {
  const results = [];
  const regex = /"((?:[^"\\]|\\.)*)"/g;
  let match;
  while ((match = regex.exec(text)) !== null) {
    results.push(unescapeTomlString(match[0]));
  }
  return results;
}

/**
 * Read minimal metadata and workspace member paths from root Cargo.toml.
 * @param {string} cargoTomlPath
 */
export function parseRootCargoToml(cargoTomlPath) {
  const defaults = {
    name: 'native-music-player',
    version: '0.1.0',
    license: 'MIT',
    description:
      'Fast, native, MIT-licensed Rust desktop music player built with egui/eframe, wgpu (iGPU-preferred), and Symphonia.',
    repository: 'https://github.com/ZerologCH/native-music-player',
    homepage: 'https://zerolog.ch/music-player/',
    authors: ['ZeroLog Public Good <info@zerolog.ch>'],
    members: [],
  };

  if (!fs.existsSync(cargoTomlPath)) {
    return defaults;
  }

  const content = fs.readFileSync(cargoTomlPath, 'utf8');
  const lines = content.split(/\r?\n/);
  let section = '';
  let collectingArrayKey = null;
  let arrayBuffer = '';

  const result = { ...defaults, members: [] };

  const assignArray = (key, rawArray) => {
    const values = extractTomlStringArray(rawArray);
    if (section === 'workspace' && key === 'members') {
      result.members = values;
    } else if (section === 'workspace.package' && key === 'authors') {
      result.authors = values;
    }
  };

  for (const rawLine of lines) {
    const line = stripTomlComment(rawLine).trim();
    if (!line) continue;

    if (collectingArrayKey) {
      arrayBuffer += ` ${line}`;
      if (line.includes(']')) {
        assignArray(collectingArrayKey, arrayBuffer);
        collectingArrayKey = null;
        arrayBuffer = '';
      }
      continue;
    }

    const sectionMatch = /^\[([^\]]+)\]$/.exec(line);
    if (sectionMatch) {
      section = sectionMatch[1].trim();
      continue;
    }

    const kvMatch = /^([A-Za-z0-9_-]+)\s*=\s*(.+)$/.exec(line);
    if (!kvMatch) continue;
    const [, key, valueRaw] = kvMatch;
    const value = valueRaw.trim();

    if (value.startsWith('[')) {
      if (value.includes(']')) {
        assignArray(key, value);
      } else {
        collectingArrayKey = key;
        arrayBuffer = value;
      }
      continue;
    }

    if (value.startsWith('"') && value.endsWith('"')) {
      const strVal = unescapeTomlString(value);
      if (section === 'workspace.package') {
        if (key === 'version') result.version = strVal;
        if (key === 'license') result.license = strVal;
        if (key === 'description') result.description = strVal;
        if (key === 'repository') result.repository = strVal;
        if (key === 'homepage') result.homepage = strVal;
      }
    }
  }

  return result;
}

/**
 * Inspect workspace member Cargo.toml files to learn local crate names and descriptions.
 * @param {string} rootDir
 * @param {string[]} members
 * @returns {Map<string, { name: string, description?: string, path: string }>}
 */
function discoverWorkspaceMembers(rootDir, members) {
  const map = new Map();
  for (const memberRel of members) {
    const memberToml = path.join(rootDir, memberRel, 'Cargo.toml');
    if (!fs.existsSync(memberToml)) continue;
    const text = fs.readFileSync(memberToml, 'utf8');
    let section = '';
    let pkgName = null;
    let pkgDesc = undefined;
    for (const rawLine of text.split(/\r?\n/)) {
      const line = stripTomlComment(rawLine).trim();
      if (!line) continue;
      const sec = /^\[([^\]]+)\]$/.exec(line);
      if (sec) {
        section = sec[1].trim();
        continue;
      }
      if (section !== 'package') continue;
      const kv = /^([A-Za-z0-9_-]+)\s*=\s*"((?:[^"\\]|\\.)*)"$/.exec(line);
      if (!kv) continue;
      if (kv[1] === 'name') pkgName = unescapeTomlString(`"${kv[2]}"`);
      if (kv[1] === 'description') pkgDesc = unescapeTomlString(`"${kv[2]}"`);
    }
    if (pkgName) {
      map.set(pkgName, { name: pkgName, description: pkgDesc, path: memberRel });
    }
  }
  return map;
}

/**
 * Parse a Cargo.lock file (version 3 or 4) into structured package records.
 * @param {string} content
 * @returns {Array<{ name: string, version: string, source?: string, checksum?: string, dependencies: string[] }>}
 */
export function parseCargoLock(content) {
  const packages = [];
  const lines = content.split(/\r?\n/);

  let current = null;
  let inDependencies = false;
  let depBuffer = '';

  const flushCurrent = () => {
    if (current && current.name && current.version) {
      packages.push(current);
    }
    current = null;
    inDependencies = false;
    depBuffer = '';
  };

  for (const rawLine of lines) {
    const line = stripTomlComment(rawLine).trim();
    if (!line) continue;

    if (inDependencies) {
      depBuffer += ` ${line}`;
      if (line.includes(']')) {
        if (current) {
          current.dependencies = extractTomlStringArray(depBuffer);
        }
        inDependencies = false;
        depBuffer = '';
      }
      continue;
    }

    if (line === '[[package]]') {
      flushCurrent();
      current = {
        name: '',
        version: '',
        source: undefined,
        checksum: undefined,
        dependencies: [],
      };
      continue;
    }

    // Any other table (e.g. [metadata]) ends the current [[package]] block
    if (line.startsWith('[')) {
      flushCurrent();
      continue;
    }

    if (!current) continue;

    const kv = /^([A-Za-z0-9_-]+)\s*=\s*(.+)$/.exec(line);
    if (!kv) continue;
    const [, key, valueRaw] = kv;
    const value = valueRaw.trim();

    if (key === 'dependencies' && value.startsWith('[')) {
      if (value.includes(']')) {
        current.dependencies = extractTomlStringArray(value);
      } else {
        inDependencies = true;
        depBuffer = value;
      }
      continue;
    }

    if (value.startsWith('"') && value.endsWith('"')) {
      const strVal = unescapeTomlString(value);
      if (key === 'name') current.name = strVal;
      else if (key === 'version') current.version = strVal;
      else if (key === 'source') current.source = strVal;
      else if (key === 'checksum') current.checksum = strVal;
    }
  }

  flushCurrent();
  return packages;
}

/**
 * Resolve a Cargo.lock dependency spec ("foo", "foo 1.2.3", or "foo 1.2.3 (source)")
 * to a parsed package's PURL / bom-ref.
 * @param {string} depSpec
 * @param {Map<string, Array<{ name: string, version: string, source?: string, purl: string }>>} byName
 * @returns {string | null}
 */
function resolveCargoDependencyRef(depSpec, byName) {
  const parts = depSpec.trim().split(/\s+/);
  if (parts.length === 0) return null;
  const name = parts[0];
  const candidates = byName.get(name);
  if (!candidates || candidates.length === 0) return null;
  if (candidates.length === 1) return candidates[0].purl;

  const version = parts[1];
  const sourceToken = parts[2] ? parts[2].replace(/^\(|\)$/g, '') : undefined;

  if (version) {
    const exact = candidates.find(
      (c) => c.version === version && (!sourceToken || c.source === sourceToken)
    );
    if (exact) return exact.purl;
    const byVersion = candidates.find((c) => c.version === version);
    if (byVersion) return byVersion.purl;
  }

  return candidates[0].purl;
}

/**
 * Extract npm package name from a lockfile v2/v3 "packages" key.
 * @param {string} pkgPath
 * @param {Record<string, unknown>} entry
 * @returns {string | null}
 */
function extractNpmPackageName(pkgPath, entry) {
  if (typeof entry.name === 'string' && entry.name.trim()) {
    return entry.name.trim();
  }
  const marker = 'node_modules/';
  const idx = pkgPath.lastIndexOf(marker);
  if (idx === -1) return null;
  const candidate = pkgPath.slice(idx + marker.length).trim();
  return candidate || null;
}

/**
 * Parse web/package-lock.json (lockfileVersion 2 and 3, plus v1 fallback)
 * into CycloneDX components and dependency edges.
 * @param {Record<string, any>} lockJson
 */
export function parseNpmPackageLock(lockJson) {
  const componentMap = new Map();
  const pathToPurl = new Map();
  const depEdges = new Map(); // purl -> Set<string>

  const addOrMergeComponent = (comp) => {
    const existing = componentMap.get(comp.purl);
    if (!existing) {
      componentMap.set(comp.purl, comp);
      return;
    }
    // Prefer runtime ("required") scope if package appears in both dev and runtime subtrees
    if (existing.scope === 'optional' && comp.scope === 'required') {
      existing.scope = 'required';
      existing.properties = existing.properties.filter(
        (p) => p.name !== 'zerolog:npmDevDependency'
      );
    }
    if (!existing.licenses && comp.licenses) {
      existing.licenses = comp.licenses;
    }
    if ((!existing.hashes || existing.hashes.length === 0) && comp.hashes && comp.hashes.length > 0) {
      existing.hashes = comp.hashes;
    }
  };

  if (lockJson && typeof lockJson.packages === 'object' && lockJson.packages !== null) {
    const entries = Object.entries(lockJson.packages);
    for (const [pkgPath, entry] of entries) {
      if (!pkgPath || !entry || typeof entry !== 'object') continue;
      if (entry.link === true && !entry.version) continue;
      const name = extractNpmPackageName(pkgPath, entry);
      const version = typeof entry.version === 'string' ? entry.version.trim() : '';
      if (!name || !version) continue;

      const purl = buildNpmPurl(name, version);
      pathToPurl.set(pkgPath, purl);

      const isDev = Boolean(entry.dev || entry.devOptional);
      const properties = [{ name: 'zerolog:ecosystem', value: 'npm' }];
      if (isDev) {
        properties.push({ name: 'zerolog:npmDevDependency', value: 'true' });
      }

      const comp = {
        type: 'library',
        'bom-ref': purl,
        name,
        version,
        purl,
        scope: isDev ? 'optional' : 'required',
        properties,
      };

      const licenses = formatCycloneDxLicenses(entry.license);
      if (licenses) comp.licenses = licenses;

      const hashes = parseSriIntegrity(entry.integrity);
      if (hashes.length > 0) comp.hashes = hashes;

      if (typeof entry.resolved === 'string' && entry.resolved.startsWith('https://')) {
        comp.externalReferences = [{ type: 'distribution', url: entry.resolved }];
      }

      addOrMergeComponent(comp);
    }

    // Resolve npm dependency edges via standard node_modules upward resolution
    const resolveNpmDep = (fromPkgPath, depName) => {
      let dir = fromPkgPath;
      while (true) {
        const candidate = dir ? `${dir}/node_modules/${depName}` : `node_modules/${depName}`;
        if (pathToPurl.has(candidate)) {
          return pathToPurl.get(candidate);
        }
        if (!dir) break;
        const idx = dir.lastIndexOf('/node_modules/');
        if (idx === -1) {
          dir = '';
        } else {
          dir = dir.slice(0, idx);
        }
      }
      return null;
    };

    for (const [pkgPath, entry] of entries) {
      if (!pkgPath || !entry || typeof entry !== 'object') continue;
      const fromPurl = pathToPurl.get(pkgPath);
      if (!fromPurl) continue;

      const deps = {
        ...(entry.dependencies || {}),
        ...(entry.optionalDependencies || {}),
      };
      const depNames = Object.keys(deps);
      if (depNames.length === 0) continue;

      if (!depEdges.has(fromPurl)) depEdges.set(fromPurl, new Set());
      const edgeSet = depEdges.get(fromPurl);
      for (const depName of depNames) {
        const target = resolveNpmDep(pkgPath, depName);
        if (target && target !== fromPurl) {
          edgeSet.add(target);
        }
      }
    }

    // Capture root web direct dependencies if root "" entry exists
    const rootEntry = lockJson.packages[''];
    const rootDeps = [];
    if (rootEntry && typeof rootEntry === 'object') {
      const merged = {
        ...(rootEntry.dependencies || {}),
        ...(rootEntry.devDependencies || {}),
        ...(rootEntry.optionalDependencies || {}),
      };
      for (const depName of Object.keys(merged)) {
        const target = resolveNpmDep('', depName);
        if (target) rootDeps.push(target);
      }
    }

    return {
      components: Array.from(componentMap.values()),
      depEdges,
      rootDeps,
    };
  }

  // Fallback for lockfileVersion 1 (recursive `dependencies` object)
  const walkV1 = (depsObj, parentPurl) => {
    if (!depsObj || typeof depsObj !== 'object') return;
    for (const [name, entry] of Object.entries(depsObj)) {
      if (!entry || typeof entry !== 'object' || typeof entry.version !== 'string') continue;
      const purl = buildNpmPurl(name, entry.version);
      const isDev = Boolean(entry.dev);
      const properties = [{ name: 'zerolog:ecosystem', value: 'npm' }];
      if (isDev) properties.push({ name: 'zerolog:npmDevDependency', value: 'true' });

      const comp = {
        type: 'library',
        'bom-ref': purl,
        name,
        version: entry.version,
        purl,
        scope: isDev ? 'optional' : 'required',
        properties,
      };
      const hashes = parseSriIntegrity(entry.integrity);
      if (hashes.length > 0) comp.hashes = hashes;
      addOrMergeComponent(comp);

      if (parentPurl) {
        if (!depEdges.has(parentPurl)) depEdges.set(parentPurl, new Set());
        depEdges.get(parentPurl).add(purl);
      }
      if (entry.dependencies) {
        walkV1(entry.dependencies, purl);
      }
    }
  };

  if (lockJson && lockJson.dependencies) {
    walkV1(lockJson.dependencies, null);
  }

  return {
    components: Array.from(componentMap.values()),
    depEdges,
    rootDeps: [],
  };
}

/**
 * Derive a deterministic RFC 4122 UUID (version 5 bit-pattern) from canonical SBOM content.
 * Ensures identical lockfiles always emit the exact same serialNumber.
 * @param {string} canonicalPayload
 * @returns {string}
 */
function deriveDeterministicUuid(canonicalPayload) {
  const hash = crypto.createHash('sha256').update(canonicalPayload).digest();
  const bytes = Buffer.from(hash.subarray(0, 16));
  bytes[6] = (bytes[6] & 0x0f) | 0x50; // version 5
  bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant
  const hex = bytes.toString('hex');
  return [
    hex.slice(0, 8),
    hex.slice(8, 12),
    hex.slice(12, 16),
    hex.slice(16, 20),
    hex.slice(20, 32),
  ].join('-');
}

/**
 * Parse author string "Name <email>" into CycloneDX author object.
 * @param {string} raw
 */
function parseAuthor(raw) {
  const match = /^(.*?)\s*<([^>]+)>\s*$/.exec(raw.trim());
  if (match) {
    return { name: match[1].trim(), email: match[2].trim() };
  }
  return { name: raw.trim() };
}

/**
 * Build a complete, deterministic CycloneDX 1.5 BOM object for the repository.
 * @param {{
 *   rootDir: string,
 *   strict?: boolean,
 *   timestamp?: string | null,
 * }} options
 */
export function generateSbom({ rootDir, strict = false, timestamp = null }) {
  const cargoTomlPath = path.join(rootDir, 'Cargo.toml');
  const cargoLockPath = path.join(rootDir, 'Cargo.lock');
  const webPkgJsonPath = path.join(rootDir, 'web', 'package.json');
  const webLockPath = path.join(rootDir, 'web', 'package-lock.json');

  const rootMeta = parseRootCargoToml(cargoTomlPath);
  const workspaceMembers = discoverWorkspaceMembers(rootDir, rootMeta.members);

  const rootBomRef = buildCargoPurl(rootMeta.name, rootMeta.version, undefined);
  const warnings = [];
  const componentByRef = new Map();
  const depEdges = new Map(); // ref -> Set<string>
  const rootDependsOn = new Set();

  let cargoLockStatus = 'parsed';
  let npmLockStatus = 'parsed';

  // 1. Parse Cargo.lock
  if (fs.existsSync(cargoLockPath)) {
    const cargoPackages = parseCargoLock(fs.readFileSync(cargoLockPath, 'utf8'));
    const byName = new Map();
    const enriched = cargoPackages.map((pkg) => {
      const purl = buildCargoPurl(pkg.name, pkg.version, pkg.source);
      const item = { ...pkg, purl };
      if (!byName.has(pkg.name)) byName.set(pkg.name, []);
      byName.get(pkg.name).push(item);
      return item;
    });

    for (const pkg of enriched) {
      const isWorkspaceMember = !pkg.source || workspaceMembers.has(pkg.name);
      const memberMeta = workspaceMembers.get(pkg.name);

      // Root desktop binary itself is represented by metadata.component; keep other workspace crates as library components
      if (pkg.purl !== rootBomRef) {
        const properties = [{ name: 'zerolog:ecosystem', value: 'cargo' }];
        if (isWorkspaceMember) {
          properties.push({ name: 'zerolog:workspaceMember', value: 'true' });
        }

        const comp = {
          type: 'library',
          'bom-ref': pkg.purl,
          name: pkg.name,
          version: pkg.version,
          purl: pkg.purl,
          scope: 'required',
          properties,
        };

        if (memberMeta?.description) {
          comp.description = memberMeta.description;
        }
        if (isWorkspaceMember) {
          comp.licenses = formatCycloneDxLicenses(rootMeta.license);
        }
        if (pkg.checksum) {
          comp.hashes = [{ alg: 'SHA-256', content: pkg.checksum.toLowerCase() }];
        }
        if (pkg.source && pkg.source.startsWith('registry+')) {
          comp.externalReferences = [
            { type: 'distribution', url: pkg.source.slice('registry+'.length) },
          ];
        } else if (pkg.source && pkg.source.startsWith('git+')) {
          comp.externalReferences = [{ type: 'vcs', url: pkg.source.slice('git+'.length) }];
        }

        componentByRef.set(pkg.purl, comp);
      }

      if (isWorkspaceMember && pkg.purl !== rootBomRef) {
        rootDependsOn.add(pkg.purl);
      }

      if (pkg.dependencies.length > 0) {
        const targetSet = pkg.purl === rootBomRef ? rootDependsOn : depEdges.get(pkg.purl) || new Set();
        for (const depSpec of pkg.dependencies) {
          const resolved = resolveCargoDependencyRef(depSpec, byName);
          if (resolved && resolved !== pkg.purl) {
            targetSet.add(resolved);
          }
        }
        if (pkg.purl !== rootBomRef && targetSet.size > 0) {
          depEdges.set(pkg.purl, targetSet);
        }
      }
    }
  } else {
    cargoLockStatus = 'missing';
    warnings.push(`Cargo.lock not found at ${cargoLockPath}; workspace crates listed without locked transitive graph.`);
    for (const member of workspaceMembers.values()) {
      const purl = buildCargoPurl(member.name, rootMeta.version, undefined);
      if (purl === rootBomRef) continue;
      componentByRef.set(purl, {
        type: 'library',
        'bom-ref': purl,
        name: member.name,
        version: rootMeta.version,
        purl,
        scope: 'required',
        ...(member.description ? { description: member.description } : {}),
        licenses: formatCycloneDxLicenses(rootMeta.license),
        properties: [
          { name: 'zerolog:ecosystem', value: 'cargo' },
          { name: 'zerolog:workspaceMember', value: 'true' },
        ],
      });
      rootDependsOn.add(purl);
    }
  }

  // 2. Parse web/package-lock.json
  let webComponentRef = null;
  if (fs.existsSync(webPkgJsonPath)) {
    const webPkg = JSON.parse(fs.readFileSync(webPkgJsonPath, 'utf8'));
    const webName = webPkg.name || 'zerolog-music-player-web';
    const webVersion = webPkg.version || rootMeta.version;
    webComponentRef = buildNpmPurl(webName, webVersion);
    componentByRef.set(webComponentRef, {
      type: 'application',
      'bom-ref': webComponentRef,
      name: webName,
      version: webVersion,
      purl: webComponentRef,
      scope: 'optional',
      ...(webPkg.description ? { description: webPkg.description } : {}),
      licenses: formatCycloneDxLicenses(webPkg.license || 'MIT'),
      properties: [
        { name: 'zerolog:ecosystem', value: 'npm' },
        { name: 'zerolog:workspaceMember', value: 'true' },
      ],
    });
    rootDependsOn.add(webComponentRef);
  }

  if (fs.existsSync(webLockPath)) {
    const npmLockJson = JSON.parse(fs.readFileSync(webLockPath, 'utf8'));
    const parsedNpm = parseNpmPackageLock(npmLockJson);

    for (const comp of parsedNpm.components) {
      componentByRef.set(comp['bom-ref'], comp);
    }

    for (const [ref, targets] of parsedNpm.depEdges.entries()) {
      if (!depEdges.has(ref)) depEdges.set(ref, new Set());
      const set = depEdges.get(ref);
      for (const t of targets) set.add(t);
    }

    if (webComponentRef && parsedNpm.rootDeps.length > 0) {
      if (!depEdges.has(webComponentRef)) depEdges.set(webComponentRef, new Set());
      const webSet = depEdges.get(webComponentRef);
      for (const t of parsedNpm.rootDeps) webSet.add(t);
    }
  } else {
    npmLockStatus = 'missing';
    warnings.push(`web/package-lock.json not found at ${webLockPath}; npm transitive dependencies omitted.`);
  }

  if (strict && (cargoLockStatus === 'missing' || npmLockStatus === 'missing')) {
    throw new Error(
      `Strict mode enabled and required lockfile(s) missing: Cargo.lock=${cargoLockStatus}, web/package-lock.json=${npmLockStatus}`
    );
  }

  // Sort components deterministically by bom-ref
  const components = Array.from(componentByRef.values()).sort((a, b) =>
    compareCodePoints(a['bom-ref'], b['bom-ref'])
  );

  // Sort properties within each component for full determinism
  for (const comp of components) {
    if (Array.isArray(comp.properties)) {
      comp.properties.sort(
        (a, b) => compareCodePoints(a.name, b.name) || compareCodePoints(a.value, b.value)
      );
    }
  }

  // Build sorted CycloneDX dependencies array
  const allRefs = new Set([rootBomRef, ...components.map((c) => c['bom-ref'])]);
  const dependencies = [];

  dependencies.push({
    ref: rootBomRef,
    dependsOn: Array.from(rootDependsOn).filter((r) => allRefs.has(r)).sort(compareCodePoints),
  });

  const sortedDepRefs = Array.from(depEdges.keys()).sort(compareCodePoints);
  for (const ref of sortedDepRefs) {
    if (!allRefs.has(ref) || ref === rootBomRef) continue;
    const targets = Array.from(depEdges.get(ref))
      .filter((t) => allRefs.has(t))
      .sort(compareCodePoints);
    if (targets.length > 0) {
      dependencies.push({ ref, dependsOn: targets });
    }
  }

  const rootComponent = {
    type: 'application',
    'bom-ref': rootBomRef,
    name: rootMeta.name,
    version: rootMeta.version,
    description: rootMeta.description,
    licenses: formatCycloneDxLicenses(rootMeta.license),
    purl: rootBomRef,
    externalReferences: [
      { type: 'vcs', url: rootMeta.repository },
      { type: 'website', url: rootMeta.homepage },
    ],
    properties: [
      { name: 'zerolog:cargoLockStatus', value: cargoLockStatus },
      { name: 'zerolog:npmLockStatus', value: npmLockStatus },
    ],
  };

  const metadata = {
    ...(timestamp ? { timestamp } : {}),
    tools: {
      components: [
        {
          type: 'application',
          name: GENERATOR_NAME,
          version: GENERATOR_VERSION,
          licenses: [{ license: { id: 'MIT' } }],
        },
      ],
    },
    authors: rootMeta.authors.map(parseAuthor),
    component: rootComponent,
    licenses: formatCycloneDxLicenses(rootMeta.license),
  };

  const canonicalSeed = JSON.stringify({
    component: rootComponent,
    components,
    dependencies,
  });
  const serialNumber = `urn:uuid:${deriveDeterministicUuid(canonicalSeed)}`;

  const bom = {
    $schema: 'http://cyclonedx.org/schema/bom-1.5.schema.json',
    bomFormat: 'CycloneDX',
    specVersion: '1.5',
    serialNumber,
    version: 1,
    metadata,
    components,
    dependencies,
  };

  return {
    bom,
    warnings,
    stats: {
      totalComponents: components.length,
      cargoComponents: components.filter((c) =>
        c.properties?.some((p) => p.name === 'zerolog:ecosystem' && p.value === 'cargo')
      ).length,
      npmComponents: components.filter((c) =>
        c.properties?.some((p) => p.name === 'zerolog:ecosystem' && p.value === 'npm')
      ).length,
      cargoLockStatus,
      npmLockStatus,
    },
  };
}

function parseCliArgs(argv) {
  const scriptDir = path.dirname(fileURLToPath(import.meta.url));
  const defaultRoot = path.resolve(scriptDir, '..');
  const opts = {
    rootDir: defaultRoot,
    outputPath: null,
    strict: false,
    timestamp: null,
    help: false,
  };

  if (process.env.SOURCE_DATE_EPOCH) {
    const secs = Number(process.env.SOURCE_DATE_EPOCH);
    if (Number.isFinite(secs)) {
      opts.timestamp = new Date(secs * 1000).toISOString();
    }
  }

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      opts.help = true;
    } else if (arg === '--strict') {
      opts.strict = true;
    } else if (arg === '--root' && argv[i + 1]) {
      opts.rootDir = path.resolve(argv[++i]);
    } else if (arg === '--output' && argv[i + 1]) {
      opts.outputPath = path.resolve(argv[++i]);
    } else if (arg === '--timestamp' && argv[i + 1]) {
      opts.timestamp = argv[++i];
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (!opts.outputPath) {
    opts.outputPath = path.join(opts.rootDir, 'sbom', 'sbom.cdx.json');
  }
  return opts;
}

function main() {
  const opts = parseCliArgs(process.argv.slice(2));
  if (opts.help) {
    console.log(
      [
        'ZeroLog Native Music Player — Deterministic CycloneDX 1.5 SBOM Generator',
        '',
        'Usage:',
        '  node sbom/generate-sbom.mjs [options]',
        '',
        'Options:',
        '  --root <dir>         Repository root directory (default: parent of sbom/)',
        '  --output <path>      Output JSON path (default: <root>/sbom/sbom.cdx.json)',
        '  --strict             Fail if Cargo.lock or web/package-lock.json is missing',
        '  --timestamp <iso>    Optional ISO-8601 timestamp (omitted by default for determinism)',
        '  -h, --help           Show this help message',
      ].join('\n')
    );
    return;
  }

  const { bom, warnings, stats } = generateSbom({
    rootDir: opts.rootDir,
    strict: opts.strict,
    timestamp: opts.timestamp,
  });

  for (const warning of warnings) {
    console.error(`[sbom] warning: ${warning}`);
  }

  fs.mkdirSync(path.dirname(opts.outputPath), { recursive: true });
  fs.writeFileSync(opts.outputPath, `${JSON.stringify(bom, null, 2)}\n`, 'utf8');

  console.log(
    `[sbom] wrote ${opts.outputPath} (${stats.totalComponents} components: ` +
      `${stats.cargoComponents} cargo [${stats.cargoLockStatus}], ` +
      `${stats.npmComponents} npm [${stats.npmLockStatus}], serial=${bom.serialNumber})`
  );
}

const isDirectRun =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));

if (isDirectRun) {
  try {
    main();
  } catch (err) {
    console.error(`[sbom] error: ${err instanceof Error ? err.message : String(err)}`);
    process.exitCode = 1;
  }
}
