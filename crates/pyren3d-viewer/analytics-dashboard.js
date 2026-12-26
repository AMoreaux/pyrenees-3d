import { escape, icon } from "./itineraries.js";

const count = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 0 });
const decimal = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 });
const date = new Intl.DateTimeFormat("fr-FR", { timeZone: "UTC", day: "numeric", month: "short" });
const updated = new Intl.DateTimeFormat("fr-FR", {
  timeZone: "UTC", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit",
});
const periods = [1, 7, 30];
const modes = { adventure: "Aventure", trail: "Trail", competition: "Compétition", stories: "Parenthèses" };
const stages = {
  players: "Ouverture du jeu", world: "Chargement de la 3D", movement: "Premier pas en Aventure",
  achievement: "Premier succès", summit: "Premier sommet",
};

function duration(seconds) {
  const total = Math.round(seconds);
  if (total < 60) return count.format(total) + " s";
  const minutes = Math.floor(total / 60);
  if (minutes < 60) return minutes + " min";
  return count.format(Math.floor(minutes / 60)) + " h " + String(minutes % 60).padStart(2, "0");
}

function metric(label, value, symbol) {
  return `<div><dt>${symbol ? icon(symbol) : ""}${label}</dt><dd>${value}</dd></div>`;
}

function bar(label, value, total, formatted) {
  const share = total ? value / total : 0;
  return `<li><span>${label}</span><b>${formatted}</b>
    <small>${total ? decimal.format(100 * share) + " %" : "—"}</small>
    <div aria-hidden="true"><i style="width:${100 * share}%"></i></div></li>`;
}

function activity(period, daily) {
  const { players, newcomers, seconds, distance_m, ascent_m, summits, loads, errors, load_ms } = period;
  const entries = Object.entries(modes).map(([key, label]) => [label, period.modes[key] ?? 0]);
  const inGame = entries.reduce((sum, [, time]) => sum + time, 0);
  entries.push(["Menus", Math.max(0, seconds - inGame)]);
  return `<dl class="ad-summary">
      ${metric("Joueurs actifs", count.format(players), "users")}
      ${metric("Nouveaux joueurs", count.format(newcomers), "user")}
      ${metric("Temps actif", duration(seconds), "clock")}
      ${metric("Par joueur actif", players ? duration(seconds / players) : "—", "gauge")}
    </dl>
    ${trend(daily, period.days)}
    <section><h2>Temps par mode</h2>
      <ul class="ad-bars">${entries.map(([label, time]) => bar(label, time, seconds, duration(time))).join("")}</ul>
    </section>
    <section><h2>Aventure</h2>
      <dl class="ad-stats">
        ${metric("Distance", decimal.format(distance_m / 1000) + " km", "route")}
        ${metric("Dénivelé positif", count.format(ascent_m) + " m", "mountain")}
        ${metric("Ascensions", count.format(summits), "flag-3")}
      </dl>
    </section>
    <section><h2>Chargement de la 3D</h2>
      <dl class="ad-stats">
        ${metric("Réussites", count.format(loads))}
        ${metric("Erreurs", count.format(errors))}
        ${metric("Durée moyenne", loads ? decimal.format(load_ms / loads / 1000) + " s" : "—")}
      </dl>
    </section>
    ${handoffStats(period)}`;
}

function handoffStats({ handoffs, handoff_alerts }) {
  if (handoffs == null || handoff_alerts == null) return "";
  return `<section class="ad-handoffs"><h2>Reprise sur un autre appareil</h2>
    <p>Fréquence de l’alerte « Derniers pas non confirmés » après une demande « Reprendre ici » en Aventure.</p>
    <dl class="ad-stats">
      ${metric("Demandes", count.format(handoffs))}
      ${metric("Alertes", count.format(handoff_alerts))}
      ${metric("Taux d’alerte", handoffs ? decimal.format(100 * handoff_alerts / handoffs) + " %" : "—")}
    </dl>
  </section>`;
}

function conversionFunnel(funnel) {
  const title = '<h2 id="funnel-title">Parcours des nouveaux joueurs</h2>';
  const start = '<section class="ad-funnel" id="funnel" aria-labelledby="funnel-title">';
  if (!funnel.players) return start + title + '<p>Aucune ouverture du jeu enregistrée.</p></section>';

  const steps = Object.entries(stages).map(([key, label]) => ({ label, value: funnel[key] }));
  const losses = steps.map(({ value }, i) => {
    const previous = steps[i - 1]?.value;
    return previous ? (previous - value) / previous : null;
  });
  const largest = Math.max(...losses);
  const percent = share => decimal.format(100 * share) + " %";
  // The upper edge represents this step, the lower one the next step.
  const inset = value => 50 * (1 - value / funnel.players) + "%";
  const rows = steps.map(({ label, value }, i) => {
    const lost = losses[i] === null ? 0 : steps[i - 1].value - value;
    const rate = losses[i] === null ? "—" : (lost ? "−" : "") + percent(losses[i]);
    return `<li>
      <i aria-hidden="true" style="--top:${inset(value)};--bottom:${inset(steps[i + 1]?.value ?? value)}"></i>
      <span>${label}</span>
      <b>${count.format(value)}<span class="ad-unit"> ${value > 1 ? "joueurs" : "joueur"}</span></b>
      <div class="ad-loss${lost && losses[i] === largest ? " ad-largest" : ""}">
        ${rate}${lost ? `<small>${count.format(lost)} ${lost > 1 ? "joueurs" : "joueur"}</small>` : ""}
      </div>
    </li>`;
  });
  return `${start}
    <div class="ad-funnel-title">
      <div>${title}<p>Depuis le début du suivi</p></div>
      <div class="ad-conversion"><b>${percent(funnel.summit / funnel.players)}</b>au premier sommet</div>
    </div>
    <div class="ad-funnel-columns" aria-hidden="true"><span>Étape</span><span>Joueurs</span><span>Baisse</span></div>
    <ol aria-label="Joueurs et baisse par rapport à l’étape précédente">${rows.join("")}</ol>
    <p>La baisse se calcule par rapport à l’étape précédente.</p>
  </section>`;
}

function journey({ funnel, retention }) {
  return `${conversionFunnel(funnel)}
    <section class="ad-returns"><h2>Retour en jeu</h2>
      <p>Part des joueurs revenus le jour indiqué après leur première visite observée. Seuls les jours terminés comptent.</p>
      <ul class="ad-bars ad-retention">${retention.map(({ days, returned, eligible }) =>
        bar("J+" + count.format(days), returned, eligible,
          count.format(returned) + " sur " + count.format(eligible))).join("")}</ul>
    </section>`;
}

function trend(daily, days) {
  const high = Math.max(1, ...daily.map(d => d.players));
  const last = daily.length - 1;
  return `<section class="ad-trend">
    <h2>Joueurs actifs par jour</h2>
    <p>30 jours · <span>Sélection en orange</span></p>
    <output for="ad-day"></output>
    <div class="ad-chart">
      ${daily.map(({ players }, index) => `<i class="${index > last - days ? "ad-current" : ""}"
        style="height:${players / high * 100}%"></i>`).join("")}
      <input id="ad-day" type="range" min="0" max="${last}" value="${last}" aria-label="Explorer les jours">
    </div>
    <div class="ad-axis">${[0, Math.floor(last / 2), last].map(index =>
      `<span>${date.format(new Date(daily[index].day))}</span>`).join("")}</div>
  </section>`;
}

export async function mountDashboard(root, client, signal, uid) {
  root.className = "hm-analytics";
  root.hidden = false;
  root.innerHTML = `<main class="ad-page">
    <header>
      <a class="hm-brand" href="/#accueil" aria-label="Retour à l’accueil"><img src="/assets/app/mark.png" alt="">Hérisson</a>
      <button data-refresh>Actualiser</button>
    </header>
    <div class="ad-intro">
      <div>
        <div class="hm-kicker">Espace créateur</div>
        <h1>Activité des joueurs</h1>
      </div>
      <section class="ad-presence" aria-label="Joueurs en ligne" hidden>
        <h2 data-online aria-live="polite"></h2>
        <ul class="ad-names"></ul>
        <p>Activité détectée dans les 90 dernières secondes</p>
      </section>
    </div>
    <div class="ad-toolbar">
      <span role="status"></span>
      <div role="group" aria-label="Période" hidden>
        ${periods.map(days => `<button data-days="${days}">${days === 1 ? "Aujourd’hui" : days + " jours"}</button>`).join("")}
      </div>
    </div>
    <div class="ad-grid"></div>
  </main>`;
  const status = root.querySelector("[role=status]");
  const group = root.querySelector("[role=group]");
  const grid = root.querySelector(".ad-grid");
  const refresh = root.querySelector("[data-refresh]");
  const online = root.querySelector("[data-online]");
  const presence = root.querySelector(".ad-presence");
  const names = root.querySelector(".ad-names");
  const page = root.ownerDocument;
  let days = 7;
  let timer, revision = 0;

  function select(data, period) {
    days = period;
    const selected = data.periods.find(item => item.days === days);
    grid.innerHTML = activity(selected, data.daily) +
      '<p class="ad-legend">Les nouveaux joueurs sont les comptes observés pour la première fois sur la période. Le temps actif inclut les menus.</p>' +
      journey(data);
    for (const button of group.querySelectorAll("button")) {
      button.setAttribute("aria-pressed", Number(button.dataset.days) === days);
      button.onclick = () => select(data, Number(button.dataset.days));
    }
    const slider = grid.querySelector("input");
    const bars = grid.querySelectorAll(".ad-chart i");
    const output = grid.querySelector("output");
    slider.oninput = () => {
      const index = Number(slider.value);
      const { day, players } = data.daily[index];
      const label = date.format(new Date(day)) + " · " + count.format(players) + (players > 1 ? " joueurs" : " joueur");
      slider.setAttribute("aria-valuetext", label);
      output.textContent = label;
      bars.forEach((bar, i) => bar.classList.toggle("ad-selected", i === index));
    };
    slider.oninput();
  }

  function stopPresence() {
    clearTimeout(timer);
    revision++;
    presence.hidden = true;
    online.textContent = "";
    names.innerHTML = "";
  }

  function clearDashboard() {
    stopPresence();
    status.textContent = "";
    group.hidden = true;
    grid.replaceChildren();
    for (const button of group.querySelectorAll("button")) button.onclick = null;
  }

  function showPresence(players) {
    if (page?.hidden || signal?.aborted) return;
    online.textContent = !Array.isArray(players) ? "Présence indisponible"
      : players.length ? count.format(players.length) + " en ligne" : "Personne en ligne";
    names.innerHTML = (players ?? []).map(name => `<li><bdi>${escape(name)}</bdi></li>`).join("");
    presence.hidden = false;
    if (page) timer = setTimeout(updatePresence, 30000);
  }

  // Do not reload the charts or disturb the selected day during a presence check.
  async function updatePresence() {
    const request = revision;
    try {
      const { data, error, status: http } = await client.rpc("analytics_online");
      if (request !== revision) return;
      if (error?.code === "42501" || http === 401 || http === 403) {
        clearDashboard();
        status.textContent = "Accès réservé au créateur du jeu.";
        return;
      }
      showPresence(error ? null : data);
    } catch {
      if (request === revision) showPresence(null);
    }
  }

  async function load(initial = false) {
    refresh.disabled = true;
    clearDashboard();
    status.textContent = "Chargement des statistiques…";
    try {
      const { data, error, status: http } = await client.rpc("analytics_dashboard");
      if (signal?.aborted) return;
      if (error?.code === "42501") {
        status.textContent = "Accès réservé au créateur du jeu.";
        if (initial && http !== 401 && !page?.body?.hidden && typeof uid === "string" &&
            /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(uid)) {
          const ref = uid.replaceAll("-", "").slice(0, 12).toLowerCase();
          status.textContent += " Référence de ton compte · " + ref;
        }
        return;
      }
      if (error) throw error;
      const time = updated.format(new Date(data.as_of));
      select(data, days);
      status.textContent = "Mis à jour le " + time + " UTC";
      showPresence(data.online_players);
      group.hidden = false;
    } catch {
      clearDashboard();
      status.textContent = "Statistiques indisponibles. Réessaie dans un instant.";
    } finally {
      refresh.disabled = false;
    }
  }
  page?.addEventListener("visibilitychange", () => {
    stopPresence();
    if (!page.hidden && !group.hidden) void updatePresence();
  }, { signal });
  signal?.addEventListener("abort", clearDashboard, { once: true });
  refresh.onclick = () => load();
  await load(true);
}
