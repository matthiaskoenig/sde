// Only the draft job has permission to write release assets.
const { createHash } = require("node:crypto");
const { readFileSync, readdirSync } = require("node:fs");

module.exports = async ({ github, context, core }) => {
  const { repo } = context;
  const tag = process.env.GITHUB_REF_NAME;
  const api = github.rest.repos;
  const releases = await github.paginate(api.listReleases, { ...repo, per_page: 100 });
  let release = releases.find((entry) => entry.tag_name === tag);
  if (release && !release.draft) throw new Error(`Already published: ${tag}`);
  if (!release) {
    const { data } = await api.createRelease({
      ...repo,
      tag_name: tag,
      name: `SDE ${tag}`,
      body: readFileSync(`releases/${tag}.md`, "utf8"),
      draft: true,
    });
    release = data;
  }

  // A retry can finish an interrupted upload without replacing any reviewed files.
  const files = readdirSync("dist");
  const existing = new Map(release.assets.map((asset) => [asset.name, asset]));
  const digest = (data) => "sha256:" + createHash("sha256").update(data).digest("hex");
  for (const [name, asset] of existing) {
    if (!files.includes(name) || asset.digest !== digest(readFileSync(`dist/${name}`))) {
      throw new Error(`Conflicting draft asset: ${name}. Review the draft before retrying.`);
    }
  }
  for (const name of files) {
    if (existing.has(name)) continue;
    const data = readFileSync(`dist/${name}`);
    const { data: uploaded } = await api.uploadReleaseAsset({
      ...repo,
      release_id: release.id,
      name,
      data,
      headers: { "content-type": "application/octet-stream" },
    });
    if (uploaded.digest !== digest(data)) throw new Error(`Upload checksum mismatch: ${name}`);
  }
  core.info(`Draft ready for review at ${release.html_url}`);
};
