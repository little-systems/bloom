const TOKEN = process.env.GITHUB_TOKEN;
const REPO = process.env.GITHUB_REPOSITORY;
const DRY_RUN = process.env.DRY_RUN === "true" || process.env.TRIAGE_DRY_RUN === "true";
const DASHBOARD_LABEL = "dashboard";
const DASHBOARD_TITLE = "Bloom — Daily maintainer dashboard";
const MAINTAINERS = new Set(
	(process.env.MAINTAINERS || "SehajveerSingh2005")
		.split(",")
		.map((login) => login.trim().toLowerCase())
		.filter(Boolean)
);
const DAY = 24 * 60 * 60 * 1000;

if (!TOKEN || !REPO?.includes("/")) {
	console.error("GITHUB_TOKEN and GITHUB_REPOSITORY (owner/name) are required.");
	process.exit(1);
}
const [owner, name] = REPO.split("/");

async function graphql(query, variables = {}) {
	const response = await fetch("https://api.github.com/graphql", {
		method: "POST",
		headers: {
			Authorization: `Bearer ${TOKEN}`,
			"Content-Type": "application/json",
			"User-Agent": "bloom-triage-dashboard"
		},
		body: JSON.stringify({ query, variables })
	});
	const data = await response.json();
	if (!response.ok || data.errors) {
		throw new Error(
			`GitHub GraphQL failed (${response.status}): ${JSON.stringify(data.errors ?? data)}`
		);
	}
	return data.data;
}

async function api(path, options = {}) {
	const response = await fetch(`https://api.github.com${path}`, {
		...options,
		headers: {
			Authorization: `Bearer ${TOKEN}`,
			Accept: "application/vnd.github+json",
			"Content-Type": "application/json",
			"User-Agent": "bloom-triage-dashboard",
			...options.headers
		}
	});
	if (!response.ok) {
		throw new Error(`GitHub API ${options.method ?? "GET"} ${path} failed (${response.status})`);
	}
	return response.json();
}

const LABELS = `labels(first: 20) { nodes { name } }`;

async function fetchOpen(kind) {
	const isIssue = kind === "issues";
	const nodes = [];
	let cursor = null;
	do {
		const data = await graphql(
			`query($owner: String!, $name: String!, $cursor: String) {
				repository(owner: $owner, name: $name) {
					${kind}(states: OPEN, first: 100, after: $cursor, orderBy: {field: UPDATED_AT, direction: DESC}) {
						nodes {
							number title url createdAt updatedAt
							author { login __typename }
							${LABELS}
							${
								isIssue
									? `comments(last: 5) { nodes { author { login __typename } body createdAt } }`
									: `isDraft mergeable mergeStateStatus reviewDecision
									   commits(last: 1) { nodes { commit { statusCheckRollup {
									     state
									     contexts(first: 20) { nodes {
									       __typename
									       ... on CheckRun { name status conclusion }
									       ... on StatusContext { context state }
									     } }
									   } } } }`
							}
						}
						pageInfo { hasNextPage endCursor }
					}
				}
			}`,
			{ owner, name, cursor }
		);
		const page = data.repository[kind];
		nodes.push(...page.nodes);
		cursor = page.pageInfo.hasNextPage ? page.pageInfo.endCursor : null;
	} while (cursor);
	return nodes;
}

const labelNames = (item) => item.labels.nodes.map((label) => label.name);
const labelText = (item) => {
	const labels = labelNames(item).filter((label) => label !== DASHBOARD_LABEL);
	return labels.length ? ` · ${labels.map((label) => `\`${label}\``).join(" ")}` : "";
};
const clean = (value, limit = 120) =>
	String(value ?? "")
		.replace(/\s+/g, " ")
		.trim()
		.slice(0, limit);
const link = (item) => `[#${item.number} ${clean(item.title)}](${item.url})`;
const author = (actor) => (actor?.login ? `@${actor.login}` : "unknown");
const day = (iso) => iso.slice(0, 10);
const ageDays = (iso, now) => Math.floor((now - new Date(iso).getTime()) / DAY);

function isBot(actor) {
	if (!actor?.login) return true;
	const login = actor.login.toLowerCase();
	return actor.__typename === "Bot" || login.endsWith("[bot]") || login === "github-actions";
}

function lastHumanComment(issue) {
	return [...(issue.comments?.nodes ?? [])]
		.reverse()
		.find((comment) => !isBot(comment.author));
}

function prState(pr) {
	const rollup = pr.commits?.nodes?.[0]?.commit?.statusCheckRollup;
	const contexts = rollup?.contexts?.nodes ?? [];
	const failure = contexts.some(
		(context) =>
			(context.__typename === "CheckRun" &&
				["FAILURE", "TIMED_OUT", "CANCELLED", "STARTUP_FAILURE"].includes(context.conclusion)) ||
			(context.__typename === "StatusContext" && ["FAILURE", "ERROR"].includes(context.state))
	);
	const actionRequired = contexts.some(
		(context) => context.__typename === "CheckRun" && context.conclusion === "ACTION_REQUIRED"
	);
	if (pr.isDraft || pr.mergeStateStatus === "DRAFT") return "draft";
	if (pr.mergeStateStatus === "DIRTY" || pr.mergeable === "CONFLICTING") return "conflicts";
	if (failure || rollup?.state === "FAILURE" || pr.mergeStateStatus === "UNSTABLE") return "failing checks";
	if (pr.mergeStateStatus === "CLEAN") return "ready";
	if (actionRequired) return "blocked on workflow approval";
	if (pr.mergeStateStatus === "BEHIND") return "behind main";
	if (pr.mergeStateStatus === "BLOCKED") return "blocked (checks/approval)";
	return "needs review";
}

function buildBody(issues, pullRequests, now = Date.now()) {
	const since = now - DAY;
	const cutoff14 = now - 14 * DAY;
	const activeIssues = issues.filter((issue) => !labelNames(issue).includes(DASHBOARD_LABEL));
	const items = [
		...activeIssues.map((issue) => ({ ...issue, kind: "issue" })),
		...pullRequests.map((pr) => ({ ...pr, kind: "pr" }))
	];
	const sections = [];
	const stamp = new Date(now).toISOString().slice(0, 16).replace("T", " ") + " UTC";
	sections.push(
		`_Updated ${stamp} · ${activeIssues.length} open issues · ${pullRequests.length} open PRs_\n\n_Deterministic summary from GitHub metadata; no AI._`
	);

	const isFresh = (item) => new Date(item.createdAt).getTime() >= since;
	const fresh = items.filter(isFresh).sort((a, b) => b.createdAt.localeCompare(a.createdAt));
	const updated = items
		.filter((item) => !isFresh(item) && new Date(item.updatedAt).getTime() >= since)
		.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));

	sections.push("## New in the last 24h");
	if (!fresh.length) sections.push("_None._");
	for (const item of fresh) {
		const who = author(item.author);
		sections.push(`- ${link(item)} · ${item.kind === "pr" ? "PR" : "issue"} · ${who}${labelText(item)}`);
	}

	sections.push("\n## Updated in the last 24h");
	if (!updated.length) sections.push("_None._");
	for (const item of updated) {
		let detail = `updated ${day(item.updatedAt)}`;
		if (item.kind === "issue") {
			const last = lastHumanComment(item);
			if (last) detail = `${author(last.author)} · ${day(last.createdAt)}: “${clean(last.body, 110)}”`;
		} else {
			detail = `PR · ${prState(item)}`;
		}
		sections.push(`- ${link(item)} · ${detail}`);
	}

	const waiting = activeIssues
		.filter((issue) => new Date(issue.updatedAt).getTime() >= cutoff14)
		.filter((issue) => !isFresh(issue))
		.map((issue) => ({ issue, last: lastHumanComment(issue) }))
		.filter(({ issue, last }) => {
			if (!last) return new Date(issue.createdAt).getTime() >= cutoff14;
			return !MAINTAINERS.has(last.author.login.toLowerCase());
		})
		.sort((a, b) => b.issue.updatedAt.localeCompare(a.issue.updatedAt));
	sections.push("\n## Needs a reply");
	if (!waiting.length) sections.push("_None._");
	for (const { issue, last } of waiting) {
		const detail = last
			? `${author(last.author)} · ${day(last.createdAt)}: “${clean(last.body, 90)}”`
			: "no replies yet";
		sections.push(`- ${link(issue)} · ${detail}${labelText(issue)}`);
	}

	const prs = pullRequests
		.map((pr) => ({ pr, state: prState(pr) }))
		.sort((a, b) => b.pr.updatedAt.localeCompare(a.pr.updatedAt));
	const ready = prs.filter(({ state }) => state === "ready");
	const drafts = prs.filter(({ state }) => state === "draft");
	const attention = prs.filter(({ state }) => state !== "ready" && state !== "draft");
	const prLine = ({ pr, state }) => {
		const stale = ageDays(pr.updatedAt, now) >= 7 ? ` · stale ${ageDays(pr.updatedAt, now)}d` : "";
		return `- ${link(pr)} · ${state} · ${author(pr.author)} · updated ${day(pr.updatedAt)}${stale}`;
	};
	sections.push("\n## Pull requests");
	sections.push("**Ready to merge**");
	if (!ready.length) sections.push("_None._");
	for (const entry of ready) sections.push(prLine(entry));
	sections.push("\n**Needs attention**");
	if (!attention.length) sections.push("_None._");
	for (const entry of attention) sections.push(prLine(entry));
	if (drafts.length) {
		sections.push(`\n**Drafts:** ${drafts.map(({ pr }) => link(pr)).join(" · ")}`);
	}

	const needsInfo = activeIssues
		.filter((issue) => labelNames(issue).includes("needs-info"))
		.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
	if (needsInfo.length) {
		sections.push("\n## Waiting on reporter");
		for (const issue of needsInfo) {
			sections.push(`- ${link(issue)} · ${author(issue.author)} · updated ${day(issue.updatedAt)}`);
		}
	}
	return sections.join("\n") + "\n";
}

async function main() {
	const [issues, pullRequests] = await Promise.all([fetchOpen("issues"), fetchOpen("pullRequests")]);
	const body = buildBody(issues, pullRequests);
	if (DRY_RUN) {
		console.log(body);
		return;
	}
	const open = await api(`/repos/${REPO}/issues?state=open&labels=${DASHBOARD_LABEL}&per_page=10`);
	const existing = open.find((issue) => !issue.pull_request);
	if (existing) {
		await api(`/repos/${REPO}/issues/${existing.number}`, {
			method: "PATCH",
			body: JSON.stringify({ body })
		});
		console.log(`Updated dashboard #${existing.number}`);
		return;
	}
	const created = await api(`/repos/${REPO}/issues`, {
		method: "POST",
		body: JSON.stringify({ title: DASHBOARD_TITLE, body, labels: [DASHBOARD_LABEL] })
	});
	try {
		await graphql(
			`mutation($id: ID!) { pinIssue(input: { issueId: $id }) { issue { number } } }`,
			{ id: created.node_id }
		);
	} catch (error) {
		console.error(`Created dashboard #${created.number}, but pinning failed: ${error.message}`);
	}
	console.log(`Created dashboard #${created.number}`);
}

await main();
