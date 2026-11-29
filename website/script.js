/**
 * DUDE Windows Utilities - Web Software Store Controller
 * Dynamically fetches and renders published applications from apps.json
 */

let allApps = [];

document.addEventListener("DOMContentLoaded", () => {
  fetchAppsCatalog();
  setupFilterListeners();
});

async function fetchAppsCatalog() {
  const grid = document.getElementById("apps-grid");
  try {
    const response = await fetch("apps.json?t=" + new Date().getTime());
    if (!response.ok) {
      throw new Error(`HTTP error! status: ${response.status}`);
    }
    const data = await response.json();
    allApps = (data.apps || []).filter(app => app.published === true);
    renderApps(allApps);
  } catch (error) {
    console.error("Failed to load catalog:", error);
    grid.innerHTML = `
      <div class="loading-state">
        <p style="color: #ff5f56;">Failed to load applications catalog.</p>
        <p style="font-size: 0.8rem; color: #a0aec0; margin-top: 8px;">Ensure apps.json is deployed alongside index.html.</p>
      </div>
    `;
  }
}

function renderApps(apps) {
  const grid = document.getElementById("apps-grid");
  if (!apps || apps.length === 0) {
    grid.innerHTML = `
      <div class="loading-state">
        <p>No published applications found in this category.</p>
      </div>
    `;
    return;
  }

  grid.innerHTML = apps.map(app => {
    const featuresList = (app.features || []).slice(0, 4).map(f => `<li>${escapeHtml(f)}</li>`).join("");
    
    let downloadButtons = "";
    if (app.installer_url && app.download_url) {
      downloadButtons = `
        <a href="${app.installer_url}" class="btn-download-primary" target="_blank" rel="noopener">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"></path><polyline points="7 10 12 15 17 10"></polyline><line x1="12" y1="15" x2="12" y2="3"></line></svg>
          Download Setup (.exe)
        </a>
        <a href="${app.download_url}" class="btn-download-secondary" target="_blank" rel="noopener">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="21 8 21 21 3 21 3 8"></polyline><line x1="10" y1="12" x2="14" y2="12"></line></svg>
          Download Portable (.zip)
        </a>
      `;
    } else if (app.installer_url) {
      downloadButtons = `
        <a href="${app.installer_url}" class="btn-download-primary" target="_blank" rel="noopener">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"></path><polyline points="7 10 12 15 17 10"></polyline><line x1="12" y1="15" x2="12" y2="3"></line></svg>
          Download Setup (.exe)
        </a>
      `;
    } else if (app.download_url) {
      downloadButtons = `
        <a href="${app.download_url}" class="btn-download-primary" target="_blank" rel="noopener">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="21 8 21 21 3 21 3 8"></polyline><line x1="10" y1="12" x2="14" y2="12"></line></svg>
          Download Package (.zip)
        </a>
      `;
    }

    return `
      <article class="app-card" data-category="${escapeHtml(app.category)}">
        <div class="app-header">
          <img src="${escapeHtml(app.icon || 'assets/icons/logo.svg')}" alt="${escapeHtml(app.name)} icon" class="app-icon" onerror="this.src='assets/icons/logo.svg'">
          <div class="app-title-group">
            <h4 class="app-title">${escapeHtml(app.name)}</h4>
            <div class="app-meta">
              <span class="badge-version">v${escapeHtml(app.version)}</span>
              <span class="badge-category">${escapeHtml(app.category)}</span>
              <span class="badge-size">${escapeHtml(app.size || '')}</span>
            </div>
          </div>
        </div>

        <p class="app-tagline">${escapeHtml(app.tagline || app.description)}</p>

        <ul class="app-features">
          ${featuresList}
        </ul>

        <div class="app-actions">
          ${downloadButtons}
        </div>
      </article>
    `;
  }).join("");
}

function setupFilterListeners() {
  const buttons = document.querySelectorAll(".filter-btn");
  buttons.forEach(btn => {
    btn.addEventListener("click", () => {
      buttons.forEach(b => b.classList.remove("active"));
      btn.classList.add("active");
      const category = btn.getAttribute("data-category");
      if (category === "all") {
        renderApps(allApps);
      } else {
        const filtered = allApps.filter(app => app.category === category);
        renderApps(filtered);
      }
    });
  });
}

function copyInstallCommand() {
  const cmd = document.getElementById("install-cmd").innerText;
  navigator.clipboard.writeText(cmd).then(() => {
    const btn = document.getElementById("copy-btn");
    const text = document.getElementById("copy-text");
    btn.classList.add("copied");
    text.innerText = "Copied to Clipboard!";
    setTimeout(() => {
      btn.classList.remove("copied");
      text.innerText = "Copy Command";
    }, 2500);
  }).catch(err => {
    console.error("Failed to copy:", err);
  });
}

function escapeHtml(str) {
  if (!str) return "";
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#039;");
}
