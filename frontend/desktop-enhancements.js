/* ============================================================================
   BonusVault Desktop Enhancements (original theme, fonts & colors preserved)
   - Frosted-glass right-click / two-finger tap Context Menu on table rows
   - Double-click any row to edit; subtle "⋯" trigger replaces noisy buttons
   - Compact / All Columns toggle (no horizontal scrolling) + expandable Details
   - Search trigger + ⌘K Command Palette
   - Local Spreadsheet File wording
   ============================================================================ */
(function () {
  const COMPACT_COLS = {
    taxes: [0, 2, 7, 8, 9, 10, 14], // Received date, Bank/Portal, Category, Amount, Status, Tax Year, Actions
    reeligibility: [0, 1, 2, 5, 9], // Account, Status, Opened, Re-eligible Date, Actions
    planning: [1, 2, 3, 5, 14], // Bank, Bonus Amount, Open Date, Close Date, Actions
  };

  let bvTableModes = { taxes: "compact", reeligibility: "compact", planning: "compact" };
  let bvCmdkItems = [];
  let bvCmdkIndex = 0;
  let activeCtxMenu = null;
  let bvInboxItems = [];
  let bvInboxOpen = false;
  let bvSettingsOverlayOpen = false;
  let bvInboxFilter = "all"; // pending | completed | all
  let bvInboxSearch = "";
  let bvInboxAccountFilter = "all"; // all | unassigned | <accountId>
  let bvInboxCounts = {};
  let bvCountsLoaded = false;
  let bvActiveShotPicker = null;
  let bvCardScale = 1;
  let bvCardScaleLoaded = false;

  function activePage() {
    if (bvSettingsOverlayOpen) return "settings";
    if (bvInboxOpen) return "inbox";
    return typeof currentPage !== "undefined" ? currentPage : "dashboard";
  }

  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }

  // --- Frosted-Glass Context Menu ---
  let activeCtxTrigger = null;
  function closeCtxMenu() {
    if (activeCtxMenu) { activeCtxMenu.remove(); activeCtxMenu = null; }
    activeCtxTrigger = null;
  }

  document.addEventListener("click", closeCtxMenu);
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeCtxMenu(); });
  window.addEventListener("resize", closeCtxMenu);
  window.addEventListener("scroll", closeCtxMenu, true);

  function showCtxMenu(x, y, items, triggerEl) {
    if (triggerEl && activeCtxMenu && activeCtxTrigger === triggerEl) {
      closeCtxMenu();
      return;
    }
    closeCtxMenu();
    if (!items.length) return;
    activeCtxTrigger = triggerEl || null;
    const menu = document.createElement("div");
    menu.className = "bv-ctx-menu";
    items.forEach((it) => {
      if (it === "---") {
        const sep = document.createElement("div");
        sep.className = "bv-ctx-sep";
        menu.appendChild(sep);
        return;
      }
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "bv-ctx-item" + (it.danger ? " danger" : "");
      btn.innerHTML = `<span>${esc(it.label)}</span>${it.shortcut ? `<span class="bv-ctx-shortcut">${esc(it.shortcut)}</span>` : ""}`;
      btn.onclick = (e) => {
        e.stopPropagation();
        closeCtxMenu();
        it.action();
      };
      menu.appendChild(btn);
    });
    document.body.appendChild(menu);

    // Keep menu inside viewport
    const r = menu.getBoundingClientRect();
    const px = Math.min(x, window.innerWidth - r.width - 12);
    const py = Math.min(y, window.innerHeight - r.height - 12);
    menu.style.left = Math.max(8, px) + "px";
    menu.style.top = Math.max(8, py) + "px";
    activeCtxMenu = menu;
  }

  function toggleRowDetails(tr, table, keepCols, headerLabels) {
    const next = tr.nextElementSibling;
    if (next && next.classList.contains("bv-dt-detail-row")) {
      next.remove();
      return;
    }
    const cells = Array.from(tr.children);
    const detail = document.createElement("tr");
    detail.className = "bv-dt-detail-row";
    const td = document.createElement("td");
    td.colSpan = keepCols ? keepCols.length : cells.length;
    const items = [];
    cells.forEach((c, idx) => {
      const hidden = keepCols && !keepCols.includes(idx);
      if (hidden && idx < headerLabels.length - 1) {
        const val = c.textContent.trim();
        if (val && val !== "—") {
          items.push(`<div class="bv-dt-detail-item"><span>${esc(headerLabels[idx])}</span><strong>${esc(val)}</strong></div>`);
        }
      }
    });
    td.innerHTML = items.length
      ? `<div class="bv-dt-detail-grid">${items.join("")}</div>`
      : `<span style="color:var(--muted);font-size:12.5px;">No extra details for this row.</span>`;
    detail.appendChild(td);
    tr.insertAdjacentElement("afterend", detail);
  }

  function buildRowActions(tr, table, page) {
    const cells = Array.from(tr.children);
    const actionCell = cells[cells.length - 1];
    const buttons = actionCell ? Array.from(actionCell.querySelectorAll("button")).filter((b) => !b.classList.contains("bv-row-menu-btn") && !b.classList.contains("bv-dt-expand-btn")) : [];
    const findBtn = (label) => buttons.find((b) => b.textContent.trim().toLowerCase().includes(label));

    const editBtn = findBtn("edit");
    const dupBtn = findBtn("duplicate");
    const createBtn = findBtn("create account");
    const delBtn = findBtn("delete");

    const headers = Array.from(table.querySelectorAll("thead th"));
    const headerLabels = headers.map((th) => th.textContent.trim() || "Actions");
    const isCompact = COMPACT_COLS[page] && (bvTableModes[page] || "compact") === "compact";

    const items = [];
    if (isCompact) {
      const isOpen = tr.nextElementSibling && tr.nextElementSibling.classList.contains("bv-dt-detail-row");
      items.push({
        label: isOpen ? "Hide Details" : "View Details",
        action: () => toggleRowDetails(tr, table, COMPACT_COLS[page], headerLabels),
      });
    } else if (tr.dataset.bvTransferId) {
      items.push({
        label: "View Details",
        action: () => window.bvOpenTransferDetailsModal(tr.dataset.bvTransferId),
      });
    }
    if (editBtn) {
      items.push({ label: "Edit", shortcut: tr.onclick ? "Click" : "", action: () => editBtn.click() });
    } else if (tr.onclick) {
      items.push({ label: "Edit", shortcut: "Click", action: () => tr.click() });
    }
    if (dupBtn) items.push({ label: "Duplicate", action: () => dupBtn.click() });
    else if (tr.dataset.bvTxnId) items.push({ label: "Duplicate", action: () => window.bvDuplicateTransaction(tr.dataset.bvTxnId) });
    else if (tr.dataset.bvTransferId) {
      items.push({ label: "Duplicate", action: () => window.bvDuplicateTransfer(tr.dataset.bvTransferId) });
      const linkedAcc = bvFindAccountForTransferId(tr.dataset.bvTransferId);
      if (linkedAcc) {
        items.push({ label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(linkedAcc.id) });
      }
    }
    if (createBtn) items.push({ label: "Create Account", action: () => createBtn.click() });
    if (delBtn) {
      if (items.length) items.push("---");
      items.push({ label: "Delete", danger: true, action: () => delBtn.click() });
    }
    return items;
  }

  function enhanceTableContextMenus() {
    const page = activePage();
    if (!["taxes", "reeligibility", "planning", "transactions", "expected-bonuses", "transfers"].includes(page)) return;
    const content = document.getElementById("content");
    if (!content) return;

    content.querySelectorAll("table").forEach((table) => {
      const bodyRows = Array.from(table.querySelectorAll("tbody tr")).filter((tr) => !tr.classList.contains("bv-dt-detail-row") && tr.children.length >= 3);
      if (!bodyRows.length) return;

      // Mark table as context-menu managed (hides cluttered inline Edit/Duplicate/Delete buttons)
      if (["taxes", "reeligibility", "planning", "transactions", "expected-bonuses", "transfers"].includes(page)) {
        table.classList.add("bv-ctx-managed");
      }

      // Add subtle usage hint once below the table card
      const card = table.closest(".card") || table.parentElement;
      if (card && !card.querySelector(".bv-ctx-hint")) {
        const hint = document.createElement("div");
        hint.className = "bv-ctx-hint";
        hint.textContent = "Click row to edit · Right-click or tap ⋯ for actions";
        card.appendChild(hint);
      }

      bodyRows.forEach((tr) => {
        if (tr.dataset.bvCtxBound === "1") return;
        tr.dataset.bvCtxBound = "1";

        // Kill sharp inline JS outline hover
        tr.onmouseenter = () => { tr.style.outline = "none"; };
        tr.onmouseleave = () => { tr.style.outline = "none"; };

        // Right-click / two-finger trackpad tap
        tr.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          e.stopPropagation();
          showCtxMenu(e.clientX, e.clientY, buildRowActions(tr, table, page));
        });

        // Double-click to edit cleanly
        tr.addEventListener("dblclick", (e) => {
          if (e.target.closest("button, input, a, select")) return;
          const cells = Array.from(tr.children);
          const actionCell = cells[cells.length - 1];
          const editBtn = actionCell && Array.from(actionCell.querySelectorAll("button")).find((b) => b.textContent.trim().toLowerCase() === "edit");
          if (editBtn) editBtn.click();
        });

        // Subtle "⋯" action trigger in last cell
        if (table.classList.contains("bv-ctx-managed")) {
          const lastCell = tr.children[tr.children.length - 1];
          if (lastCell && !lastCell.querySelector(".bv-row-menu-btn")) {
            const more = document.createElement("button");
            more.type = "button";
            more.className = "bv-row-menu-btn";
            more.setAttribute("aria-label", "Row actions");
            more.title = "More actions (right-click or double-click row)";
            more.textContent = "⋯";
            more.onclick = (e) => {
              e.stopPropagation();
              const r = more.getBoundingClientRect();
              showCtxMenu(r.right - 190, r.bottom + 6, buildRowActions(tr, table, page), more);
            };
            lastCell.appendChild(more);
          }
        }
      });
    });
  }

  // --- Sidebar Search Button ---
  function injectSidebarSearch() {
    const sidebar = document.querySelector(".sidebar");
    const nav = sidebar && sidebar.querySelector(".nav");
    if (!sidebar || !nav || sidebar.querySelector(".bv-dt-search-btn")) return;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "bv-dt-search-btn";
    btn.innerHTML = `<span>Search…</span><kbd>⌘K</kbd>`;
    btn.onclick = openCmdk;
    sidebar.insertBefore(btn, nav);
  }

  // --- Command Palette (⌘K) ---
  function buildCmdk() {
    if (document.getElementById("bv-cmdk")) return;
    const root = document.createElement("div");
    root.id = "bv-cmdk";
    root.className = "bv-cmdk-backdrop";
    root.innerHTML = `
      <div class="bv-cmdk-panel" role="dialog" aria-modal="true" aria-label="Search BonusVault">
        <input id="bv-cmdk-input" class="bv-cmdk-input" placeholder="Search pages, accounts, portal offers, or actions…" autocomplete="off" />
        <div id="bv-cmdk-list" class="bv-cmdk-list"></div>
        <div class="bv-cmdk-footer"><span>↑↓ Navigate</span><span>↵ Open</span><span>Esc Close</span></div>
      </div>
    `;
    root.addEventListener("click", (e) => { if (e.target === root) closeCmdk(); });
    document.body.appendChild(root);

    const input = document.getElementById("bv-cmdk-input");
    input.addEventListener("input", () => { bvCmdkIndex = 0; renderCmdk(input.value); });
    input.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        bvCmdkIndex = Math.min(bvCmdkItems.length - 1, bvCmdkIndex + 1);
        highlightCmdk();
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        bvCmdkIndex = Math.max(0, bvCmdkIndex - 1);
        highlightCmdk();
      } else if (e.key === "Enter") {
        e.preventDefault();
        const item = bvCmdkItems[bvCmdkIndex];
        if (item) { closeCmdk(); item.run(); }
      } else if (e.key === "Escape") {
        closeCmdk();
      }
    });
  }

  function gatherCmdkItems(q) {
    const query = (q || "").trim().toLowerCase();
    const items = [
      { group: "Actions", title: "+ New Bank Account", meta: "Create", run: () => typeof newAccount === "function" && newAccount() },
      { group: "Actions", title: "+ New Portal Offer", meta: "Create", run: () => typeof bvPortalEdit === "function" && bvPortalEdit() },
      { group: "Actions", title: "+ New Transaction", meta: "Create", run: () => { navigate("transactions", { allowAdvanced: true }); typeof newTransaction === "function" && newTransaction(); } },
      { group: "Actions", title: "+ New Income Event", meta: "Create", run: () => { navigate("taxes"); setTimeout(() => typeof bvIncomeEdit === "function" && bvIncomeEdit(), 120); } },
      { group: "Actions", title: "↻ Sync from iPhone (iCloud)", meta: "Sync", run: () => bvRunSyncPoll(true) },
      { group: "Actions", title: "Reset Dashboard Layout", meta: "Layout", run: () => bvResetDashboardLayout() },
      ...((window.__bvOfflineApp || window.__bvScriptable) ? [] : [
        { group: "Storage", title: "Open Local Screenshot Previews Folder", meta: "Finder", run: () => bvOpenFolder("local_previews") },
        { group: "Storage", title: "Open iCloud BonusVault Folder", meta: "Finder", run: () => bvOpenFolder("icloud_root") },
        { group: "Storage", title: "Open Excel Workbooks Folder (.xlsx)", meta: "Finder", run: () => bvOpenFolder("csv_sheets") },
        { group: "Storage", title: "Open Scriptable Thumbs Mirror Folder", meta: "Finder", run: () => bvOpenFolder("scriptable_thumbs") },
      ]),
      { group: "Pages", title: "Media & Inbox (Screenshots)", meta: "Page", run: () => openInboxPage() },
      { group: "Pages", title: "Dashboard", meta: "Page", run: () => navigate("dashboard") },
      { group: "Pages", title: "Accounts & Portal Offers", meta: "Page", run: () => navigate("accounts") },
      { group: "Pages", title: "Transactions", meta: "Page", run: () => navigate("transactions", { allowAdvanced: true }) },
      { group: "Pages", title: "Fee Tracker", meta: "Page", run: () => navigate("fees", { allowAdvanced: true }) },
      { group: "Pages", title: "Planned Transfers", meta: "Page", run: () => navigate("transfers", { allowAdvanced: true }) },
      { group: "Pages", title: "Expected Bonuses", meta: "Page", run: () => navigate("expected-bonuses", { allowAdvanced: true }) },
      { group: "Pages", title: "Bonus Planning", meta: "Page", run: () => navigate("planning", { allowAdvanced: true }) },
      { group: "Pages", title: "Account History and Re-eligibility", meta: "Page", run: () => navigate("reeligibility", { allowAdvanced: true }) },
      { group: "Pages", title: "Taxes — Income Events", meta: "Page", run: () => navigate("taxes") },
      { group: "Pages", title: "Settings", meta: "Page", run: () => navigate("settings") },
    ];
    const liveAcc = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    liveAcc.forEach((a) => items.push({
      group: "Bank Accounts",
      title: a.accountName || a.bank || "Account",
      meta: a.status === "active" ? "Active" : "Inactive",
      run: () => typeof editAccount === "function" && editAccount(a.id),
    }));
    const livePort = typeof portalOffers !== "undefined" && Array.isArray(portalOffers) ? portalOffers : [];
    livePort.forEach((p) => items.push({
      group: "Portal Offers",
      title: `${p.portal || "Portal"} — ${p.bankOffer || "Offer"}`,
      meta: p.status || "Offer",
      run: () => typeof bvPortalEdit === "function" && bvPortalEdit(p.id),
    }));

    if (!query) return items.slice(0, 26);
    return items.filter((i) => `${i.title} ${i.group} ${i.meta}`.toLowerCase().includes(query)).slice(0, 30);
  }

  function renderCmdk(q) {
    const list = document.getElementById("bv-cmdk-list");
    if (!list) return;
    bvCmdkItems = gatherCmdkItems(q);
    if (!bvCmdkItems.length) {
      list.innerHTML = `<div style="padding:24px;text-align:center;color:var(--muted);">No matches found</div>`;
      return;
    }
    let html = "", last = "";
    bvCmdkItems.forEach((item, idx) => {
      if (item.group !== last) { last = item.group; html += `<div class="bv-cmdk-group">${esc(last)}</div>`; }
      html += `<div class="bv-cmdk-item${idx === bvCmdkIndex ? " active" : ""}" data-idx="${idx}"><span>${esc(item.title)}</span><span class="bv-cmdk-item-meta">${esc(item.meta)}</span></div>`;
    });
    list.innerHTML = html;
    list.querySelectorAll(".bv-cmdk-item").forEach((el) => {
      el.onclick = () => { const it = bvCmdkItems[Number(el.dataset.idx)]; if (it) { closeCmdk(); it.run(); } };
    });
  }

  function highlightCmdk() {
    document.querySelectorAll(".bv-cmdk-item").forEach((el) => {
      const active = Number(el.dataset.idx) === bvCmdkIndex;
      el.classList.toggle("active", active);
      if (active) el.scrollIntoView({ block: "nearest" });
    });
  }

  function openCmdk() {
    const root = document.getElementById("bv-cmdk");
    const input = document.getElementById("bv-cmdk-input");
    if (!root || !input) return;
    root.classList.add("open");
    input.value = "";
    bvCmdkIndex = 0;
    renderCmdk("");
    setTimeout(() => input.focus(), 10);
  }

  function closeCmdk() {
    const root = document.getElementById("bv-cmdk");
    if (root) root.classList.remove("open");
  }

  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      const root = document.getElementById("bv-cmdk");
      if (root && root.classList.contains("open")) closeCmdk();
      else openCmdk();
    }
  });

  let bvAccountsFilter = "all"; // all | active | inactive

  function bvClassifyAccountCard(card) {
    const txt = (card.textContent || "").toLowerCase();
    if (/\binactive\b/.test(txt)) return "inactive";
    if (/\bactive\b/.test(txt)) return "active";
    return "other"; // portal offers or other cards
  }

  function bvApplyAccountsFilter(content, searchInput) {
    const q = ((searchInput && searchInput.value) || "").trim().toLowerCase();
    let totalCount = 0, activeCount = 0, inactiveCount = 0;
    content.querySelectorAll(".account-card").forEach((c) => {
      const kind = bvClassifyAccountCard(c);
      if (kind === "inactive") {
        c.classList.add("bv-account-inactive");
        inactiveCount++;
        totalCount++;
      } else if (kind === "active") {
        c.classList.remove("bv-account-inactive");
        activeCount++;
        totalCount++;
      } else {
        c.classList.remove("bv-account-inactive");
      }
      const matchSearch = !q || c.textContent.toLowerCase().includes(q);
      const matchStatus = bvAccountsFilter === "all" || kind === "other" || kind === bvAccountsFilter;
      c.style.display = matchSearch && matchStatus ? "" : "none";
    });
    const grp = content.querySelector(".bv-acc-status-seg");
    if (grp) {
      const bAll = grp.querySelector('[data-f="all"]');
      const bAct = grp.querySelector('[data-f="active"]');
      const bIna = grp.querySelector('[data-f="inactive"]');
      if (bAll) bAll.textContent = `All (${totalCount})`;
      if (bAct) bAct.textContent = `Active (${activeCount})`;
      if (bIna) bIna.textContent = `Inactive (${inactiveCount})`;
    }
  }

  // --- Inline Search & Fit Screen / All Columns Toggle ---
  function injectToolbar() {
    const page = activePage();
    if (!["accounts", "transactions", "expected-bonuses", "planning", "reeligibility", "taxes"].includes(page)) return;
    const content = document.getElementById("content");
    if (!content || content.querySelector(".bv-dt-toolbar")) return;
    const header = content.querySelector(".header");
    if (!header) return;

    const toolbar = document.createElement("div");
    toolbar.className = "bv-dt-toolbar";

    const search = document.createElement("input");
    search.className = "bv-dt-inline-search";
    search.placeholder = page === "accounts" ? "Search accounts & portal offers…" : "Search rows…";
    search.addEventListener("input", () => {
      const q = search.value.trim().toLowerCase();
      if (page === "accounts") {
        bvApplyAccountsFilter(content, search);
      } else {
        content.querySelectorAll(".bv-full-card").forEach((c) => {
          c.style.display = !q || c.textContent.toLowerCase().includes(q) ? "" : "none";
        });
        content.querySelectorAll("table tbody tr:not(.bv-dt-detail-row)").forEach((tr) => {
          const match = !q || tr.textContent.toLowerCase().includes(q);
          tr.style.display = match ? "" : "none";
          const next = tr.nextElementSibling;
          if (next && next.classList.contains("bv-dt-detail-row") && !match) next.remove();
        });
      }
    });
    toolbar.appendChild(search);

    if (page === "accounts") {
      const seg = document.createElement("div");
      seg.className = "bv-dt-seg bv-acc-status-seg bv-dt-toggle-group";
      seg.innerHTML = `
        <button type="button" class="bv-dt-toggle-btn${bvAccountsFilter === "all" ? " active" : ""}" data-f="all">All</button>
        <button type="button" class="bv-dt-toggle-btn${bvAccountsFilter === "active" ? " active" : ""}" data-f="active">Active</button>
        <button type="button" class="bv-dt-toggle-btn${bvAccountsFilter === "inactive" ? " active" : ""}" data-f="inactive">Inactive</button>
      `;
      seg.querySelectorAll("button").forEach((b) => {
        b.onclick = () => {
          bvAccountsFilter = b.dataset.f;
          seg.querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
          bvApplyAccountsFilter(content, search);
          if (typeof bvSyncSegThumbs === "function") bvSyncSegThumbs();
        };
      });
      toolbar.appendChild(seg);
      // Apply initial counts & inactive styling right away
      header.insertAdjacentElement("afterend", toolbar);
      bvApplyAccountsFilter(content, search);
      return;
    }

    if (COMPACT_COLS[page]) {
      const mode = bvTableModes[page] || "compact";
      const grp = document.createElement("div");
      grp.className = "bv-dt-toggle-group";
      grp.innerHTML = `
        <button type="button" class="bv-dt-toggle-btn${mode === "compact" ? " active" : ""}" data-m="compact">Compact</button>
        <button type="button" class="bv-dt-toggle-btn${mode === "all" ? " active" : ""}" data-m="all">Full View</button>
      `;
      grp.querySelectorAll("button").forEach((b) => {
        b.onclick = () => {
          bvTableModes[page] = b.dataset.m;
          grp.querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
          applyCompactTable(page, true);
        };
      });
      toolbar.appendChild(grp);
    }

    header.insertAdjacentElement("afterend", toolbar);
  }

  function applyCompactTable(page, force) {
    const keep = COMPACT_COLS[page];
    if (!keep) return;
    const content = document.getElementById("content");
    if (!content) return;

    const table = Array.from(content.querySelectorAll("table")).find((t) => t.querySelectorAll("thead th").length >= 8);
    if (!table) return;
    const wrap = table.closest(".card") || table.parentElement;
    const isCompact = (bvTableModes[page] || "compact") === "compact";
    const existingFull = content.querySelector(".bv-full-list");

    if (!isCompact) {
      // Full View: render stacked vertical cards with EVERY column — zero horizontal scrolling
      wrap.style.display = "none";
      const rows = Array.from(table.querySelectorAll("tbody tr")).filter((tr) => !tr.classList.contains("bv-dt-detail-row") && tr.children.length >= 3);
      const sig = `${page}_${rows.length}_${rows.map((r) => r.textContent.length).join(",")}`;
      if (!force && existingFull && existingFull.dataset.sig === sig) {
        return; // Already rendered for these exact rows — never flicker or rebuild
      }
      if (existingFull) existingFull.remove();

      const headers = Array.from(table.querySelectorAll("thead th")).map((th) => th.textContent.trim());
      const list = document.createElement("div");
      list.className = "bv-full-list";
      list.dataset.sig = sig;

      rows.forEach((tr) => {
        const cells = Array.from(tr.children);
        const card = document.createElement("div");
        card.className = "bv-full-card";

        // Pick a smart headline, amount, and action menu
        const titleIdx = page === "taxes" ? 2 : (page === "planning" ? 1 : 0);
        const amtIdx = page === "taxes" ? 8 : (page === "planning" ? 2 : -1);
        const titleText = (cells[titleIdx] && cells[titleIdx].textContent.trim()) || "Record";
        const amtText = amtIdx >= 0 && cells[amtIdx] ? cells[amtIdx].textContent.trim() : "";

        const head = document.createElement("div");
        head.className = "bv-full-card-head";
        const titleColor = cells[titleIdx] ? getComputedStyle(cells[titleIdx]).color : "";
        const amtColor = amtIdx >= 0 && cells[amtIdx] ? getComputedStyle(cells[amtIdx]).color : "";
        // Match Compact View row background tint directly (inline style works even when table is hidden)
        const inlineBg = (tr.style.background || tr.style.backgroundColor || "").trim();
        if (inlineBg) {
          card.style.background = inlineBg;
        }
        if (page === "taxes") {
          const statusVal = (cells[9] && cells[9].textContent.trim()) || "";
          if (statusVal === "Received") {
            card.classList.add("bv-status-received");
            card.style.background = inlineBg || "rgba(33, 185, 105, 0.12)";
            card.style.borderColor = "rgba(33, 185, 105, 0.35)";
          } else if (statusVal === "Expected") {
            card.classList.add("bv-status-expected");
            card.style.background = inlineBg || "rgba(240, 183, 36, 0.10)";
            card.style.borderColor = "rgba(240, 183, 36, 0.35)";
          } else if (statusVal === "Not Received") {
            card.classList.add("bv-status-missed");
            card.style.background = inlineBg || "rgba(255, 85, 85, 0.10)";
            card.style.borderColor = "rgba(255, 85, 85, 0.35)";
          } else {
            card.style.background = inlineBg || "rgba(150, 150, 150, 0.06)";
          }
        }
        head.innerHTML = `
          <span class="bv-full-card-title" ${titleColor ? `style="color:${titleColor}"` : ""}>${esc(titleText)}</span>
          <div class="bv-full-card-right">
            ${amtText ? `<span class="bv-full-card-amount" ${amtColor ? `style="color:${amtColor}"` : ""}>${esc(amtText)}</span>` : ""}
            <button type="button" class="bv-row-menu-btn" title="More actions (right-click or double-click)" aria-label="Row actions">⋯</button>
          </div>
        `;

        const grid = document.createElement("div");
        grid.className = "bv-full-grid";
        cells.forEach((c, idx) => {
          if (idx === cells.length - 1 || idx === titleIdx || idx === amtIdx) return;
          const label = headers[idx] || "";
          const val = c.textContent.trim();
          if (!label || !val || val === "—") return;
          const cellColor = getComputedStyle(c).color;
          const isPlain = !c.querySelector("span, a, div, strong, em, small, code, .bv-pill, .bv-badge");
          const field = document.createElement("div");
          field.className = "bv-full-field" + (val.length > 60 || label.toLowerCase().includes("note") ? " wide" : "");
          if (isPlain) {
            field.innerHTML = `<span>${esc(label)}</span><strong ${cellColor ? `style="color:${cellColor}"` : ""}>${esc(val)}</strong>`;
          } else {
            const strong = document.createElement("strong");
            if (cellColor) strong.style.color = cellColor;
            // Clone visual markup while stripping buttons/menus to keep Full View clean
            const clone = c.cloneNode(true);
            clone.querySelectorAll("button, .bv-row-menu-btn").forEach((b) => b.remove());
            strong.innerHTML = clone.innerHTML;
            const lbl = document.createElement("span");
            lbl.textContent = label;
            field.appendChild(lbl);
            field.appendChild(strong);
          }
          grid.appendChild(field);
        });

        card.appendChild(head);
        card.appendChild(grid);

        const moreBtn = head.querySelector(".bv-row-menu-btn");
        moreBtn.onclick = (e) => {
          e.stopPropagation();
          const r = moreBtn.getBoundingClientRect();
          showCtxMenu(r.right - 190, r.bottom + 6, buildRowActions(tr, table, page), e.currentTarget);
        };
        card.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          e.stopPropagation();
          showCtxMenu(e.clientX, e.clientY, buildRowActions(tr, table, page));
        });
        const openCardEditor = () => {
          const actionCell = cells[cells.length - 1];
          const editBtn = actionCell && Array.from(actionCell.querySelectorAll("button")).find((b) => b.textContent.trim().toLowerCase() === "edit");
          if (editBtn) {
            editBtn.click();
          } else {
            tr.click();
          }
        };
        card.addEventListener("click", (e) => {
          if (e.target.closest("button, a, input, select, textarea, .bv-note-toggle")) return;
          const sel = window.getSelection && String(window.getSelection()).trim();
          if (sel) return;
          openCardEditor();
        });
        card.addEventListener("dblclick", openCardEditor);

        list.appendChild(card);
      });

      wrap.insertAdjacentElement("afterend", list);
      return;
    }

    // Compact mode: show Fit Screen table and remove Full View cards
    if (existingFull) existingFull.remove();
    wrap.style.display = "";
    wrap.classList.add("bv-dt-compact-wrap");

    const headers = Array.from(table.querySelectorAll("thead th"));
    headers.forEach((th, idx) => {
      th.classList.toggle("bv-dt-hidden-col", !keep.includes(idx));
    });

    if (force) {
      table.querySelectorAll("tr.bv-dt-detail-row").forEach((r) => r.remove());
    }

    table.querySelectorAll("tbody tr").forEach((tr) => {
      if (tr.classList.contains("bv-dt-detail-row")) return;
      const cells = Array.from(tr.children);
      if (cells.length < 3) return;
      cells.forEach((td, idx) => {
        td.classList.toggle("bv-dt-hidden-col", !keep.includes(idx));
      });
    });
  }

  // --- Rename Google Sheets Connection -> Local Spreadsheet File ---
  function localizeSpreadsheetLabels() {
    const content = document.getElementById("content");
    if (!content) return;

    const connCard = content.querySelector(".bv-settings-connection");
    if (connCard) {
      const h3 = connCard.querySelector("h3");
      if (h3) h3.textContent = "Excel Workbook (.xlsx, Auto-Saved)";
      const sub = connCard.querySelector(".bv-settings-card-header .bv-muted");
      if (sub) sub.textContent = "One workbook per profile containing all 8 tabs (Accounts, Income, Archive, Offers, Transactions, Transfers, Plans).";
      const lbl = connCard.querySelector('label[for="bv-sheet-url"]');
      if (lbl) lbl.textContent = "Workbook folder path (defaults to your sync folder)";
      const input = connCard.querySelector("#bv-sheet-url");
      if (input) {
        input.type = "text";
        input.placeholder = "Leave blank to save inside your sync folder / sheets";
      }
      const newBtn = connCard.querySelector("#bv-new-sheet-button");
      if (newBtn) newBtn.textContent = "Reveal Workbook";
      const hint = connCard.querySelector(".bv-settings-hint");
      if (hint) hint.textContent = "Auto-saves BonusVault - <Profile>.xlsx into your sync folder (opens in Excel, Numbers, Google Sheets, or LibreOffice). Leave path blank & Save to reset to default.";
    }

    if (activePage() === "reeligibility") {
      content.querySelectorAll("button").forEach((b) => {
        if (b.textContent.includes("Sync website")) b.textContent = "Export Local CSVs";
        if (b.textContent.includes("Refresh from Google Sheets")) b.textContent = "Refresh Local View";
      });
    }
  }

  // --- Note Clamping + Clickable "Read more" Note Reader Modal ---
  function openNoteModal(title, fullText) {
    const existing = document.getElementById("bv-note-modal");
    if (existing) existing.remove();
    const wrap = document.createElement("div");
    wrap.id = "bv-note-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="Full note">
        <div class="bv-note-modal-head">
          <h3>${esc(title || "Note")}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close note">×</button>
        </div>
        <div class="bv-note-modal-body">${esc(fullText)}</div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-note-copy">Copy Note</button>
          <button type="button" class="btn btn-primary" id="bv-note-close">Done</button>
        </div>
      </div>
    `;
    const close = () => wrap.remove();
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(); });
    wrap.querySelector(".bv-acc-close").onclick = close;
    wrap.querySelector("#bv-note-close").onclick = close;
    wrap.querySelector("#bv-note-copy").onclick = () => {
      try { navigator.clipboard.writeText(fullText); } catch (_) {}
      if (typeof showToast === "function") showToast("Note copied");
    };
    const onKey = (e) => {
      if (e.key === "Escape") { close(); document.removeEventListener("keydown", onKey); }
    };
    document.addEventListener("keydown", onKey);
    document.body.appendChild(wrap);
  }

  function enhanceLongNotes() {
    const content = document.getElementById("content");
    if (!content) return;
    content.querySelectorAll("table").forEach((table) => {
      const headers = Array.from(table.querySelectorAll("thead th")).map((th) => th.textContent.trim().toLowerCase());
      const noteIdx = headers.findIndex((h) => h.includes("note"));
      if (noteIdx < 0) return;

      table.querySelectorAll("tbody tr:not(.bv-dt-detail-row)").forEach((tr) => {
        const td = tr.children[noteIdx];
        if (!td || td.dataset.bvNoteClamped === "1") return;
        const fullText = td.textContent.trim();
        const clampMin = (typeof window !== "undefined" && window.innerWidth < 860) ? 40 : 75;
        if (!fullText || fullText === "—" || fullText.length < clampMin) return;
        td.dataset.bvNoteClamped = "1";

        const rowTitle = (tr.children[0] && tr.children[0].textContent.trim()) || "Note";
        td.innerHTML = "";
        const preview = document.createElement("div");
        preview.className = "bv-note-clamp";
        preview.textContent = fullText;

        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "bv-note-more-btn";
        btn.textContent = "Read more ▸";
        btn.onclick = (e) => {
          e.stopPropagation();
          openNoteModal(rowTitle, fullText);
        };
        td.appendChild(preview);
        td.appendChild(btn);
      });
    });
  }

  function polishTaxesToolbar() {
    if (activePage() !== "taxes") return;
    const content = document.getElementById("content");
    if (!content) return;
    const refreshBtn = Array.from(content.querySelectorAll("button")).find((b) => b.getAttribute("onclick") === "bvIncomeReload()");
    if (refreshBtn && refreshBtn.textContent.trim() !== "↻") {
      refreshBtn.textContent = "↻";
      refreshBtn.title = "Refresh income ledger";
      refreshBtn.setAttribute("aria-label", "Refresh income ledger");
    }
    const missingBtn = document.getElementById("bv-missing-toggle");
    if (missingBtn && missingBtn.textContent.includes("Review Missing Income")) {
      const badge = document.getElementById("bv-missing-count");
      const countText = badge ? badge.textContent : "";
      missingBtn.innerHTML = `Missing Income <span id="bv-missing-count">${esc(countText)}</span>`;
    }
    const delBtn = document.getElementById("bv-archive-toggle");
    if (delBtn && delBtn.textContent.trim() === "Deleted / Restore") {
      delBtn.textContent = "Archive";
      delBtn.title = "View deleted entries and restore";
    }
  }

  // ============================================================================
  // Interactive Upcoming Interventions (Right-Click / ⋯ / Smart Complete Modals)
  // ============================================================================
  function todayISO() {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function openInterventionModal(title, subtitle, bodyHTML, onSave, saveLabel) {
    const existing = document.getElementById("bv-iv-modal");
    if (existing) existing.remove();
    const wrap = document.createElement("div");
    wrap.id = "bv-iv-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="${esc(title)}">
        <div class="bv-note-modal-head">
          <div>
            <h3>${esc(title)}</h3>
            ${subtitle ? `<div style="font-size:12.5px;color:var(--muted);margin-top:3px;">${esc(subtitle)}</div>` : ""}
          </div>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body" style="white-space:normal;">${bodyHTML}</div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-iv-cancel">Cancel</button>
          <button type="button" class="btn btn-primary" id="bv-iv-save">${esc(saveLabel || "Save & Update")}</button>
        </div>
      </div>
    `;
    const close = () => wrap.remove();
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(); });
    wrap.querySelector(".bv-acc-close").onclick = close;
    wrap.querySelector("#bv-iv-cancel").onclick = close;
    wrap.querySelector("#bv-iv-save").onclick = () => onSave(wrap, close);
    document.body.appendChild(wrap);
    return wrap;
  }

  function syncAfterUpdate(msg) {
    if (typeof showToast === "function") showToast(msg);
    if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
    else if (typeof loadData === "function") loadData(() => typeof renderPage === "function" && renderPage(activePage()));
  }

  // --- Undo Toast ---
  let undoTimer = null;
  function showUndoToast(message, onUndo) {
    const prev = document.querySelector(".bv-undo-toast");
    if (prev) prev.remove();
    clearTimeout(undoTimer);
    const toast = document.createElement("div");
    toast.className = "bv-undo-toast";
    toast.innerHTML = `<span>${esc(message)}</span>`;
    if (typeof onUndo === "function") {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "bv-undo-btn";
      btn.textContent = "Undo";
      btn.onclick = () => {
        clearTimeout(undoTimer);
        toast.remove();
        onUndo();
      };
      toast.appendChild(btn);
    }
    document.body.appendChild(toast);
    undoTimer = setTimeout(() => toast.remove(), 6500);
  }

  // --- #2 Copy Offer Summary ---
  function copyOfferSummary(acc) {
    if (!acc) return;
    const total = (Number(acc.promoBonus) || 0) + (Number(acc.interest) || 0) + (Number(acc.otherTaxable) || 0);
    const lines = [
      `${acc.accountName || acc.bank || "Account"} (${acc.status || "active"})`,
      total ? `Expected Bonus: $${total.toLocaleString()}` : null,
      acc.openDate ? `Opened: ${acc.openDate}` : null,
      Number(acc.directDepositRequired) > 0 ? `DD Requirement: $${Number(acc.directDepositRequired).toLocaleString()}${acc.directDepositDeadline ? " by " + acc.directDepositDeadline : ""}` : null,
      acc.feeRequirement ? `Fee Waiver: ${acc.feeRequirement}${acc.feeFrequency ? " (" + acc.feeFrequency + ")" : ""}` : null,
      Number(acc.minimumBalance) > 0 ? `Min Balance: $${Number(acc.minimumBalance).toLocaleString()}` : null,
      acc.closeDate ? `Planned Close: ${acc.closeDate}` : null,
      acc.actualCloseDate ? `Actual Close: ${acc.actualCloseDate}` : null,
      acc.doctorOfCreditLink ? `Offer Link: ${acc.doctorOfCreditLink}` : null,
    ].filter(Boolean);
    const text = lines.join("\n");
    try { navigator.clipboard.writeText(text); } catch (_) {}
    if (typeof showToast === "function") showToast("Offer summary copied");
  }

  // --- #3 Quick-Log Deposit / Bonus Modal ---
  function quickLogTransaction(acc) {
    if (!acc) return;
    openInterventionModal(
      "Quick-Log Transaction",
      acc.accountName || acc.bank,
      `
        <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Type</label>
        <select id="bv-ql-type" style="width:100%;margin-bottom:12px;">
          <option value="Direct Deposit">Direct Deposit</option>
          <option value="Fake DD">Fake DD</option>
          <option value="Real DD">Real DD</option>
          <option value="Deposit">Deposit</option>
          <option value="Bonus">Bonus (Promo)</option>
          <option value="Interest">Interest</option>
        </select>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-bottom:12px;">
          <div>
            <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Amount ($)</label>
            <input id="bv-ql-amount" type="number" step="0.01" placeholder="${Number(acc.directDepositRequired) > 0 ? acc.directDepositRequired : "0.00"}" style="width:100%;margin:0;" />
          </div>
          <div>
            <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Date</label>
            <input id="bv-ql-date" type="date" value="${todayISO()}" style="width:100%;margin:0;" />
          </div>
        </div>
        <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Notes (optional)</label>
        <input id="bv-ql-notes" type="text" placeholder="e.g., Push from Fidelity" style="width:100%;margin:0;" />
      `,
      (modal, close) => {
        const amt = parseFloat(modal.querySelector("#bv-ql-amount").value);
        if (!Number.isFinite(amt) || amt <= 0) {
          if (typeof showToast === "function") showToast("Enter a valid amount");
          return;
        }
        const txn = {
          accountId: acc.id,
          bank: acc.bank || "",
          type: modal.querySelector("#bv-ql-type").value,
          amount: amt,
          date: modal.querySelector("#bv-ql-date").value || todayISO(),
          notes: modal.querySelector("#bv-ql-notes").value.trim(),
        };
        google.script.run.withSuccessHandler((created) => {
          close();
          if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
          showUndoToast(`Logged $${amt.toLocaleString()} ${txn.type}`, () => {
            if (created && created.id) {
              google.script.run.withSuccessHandler(() => syncAfterUpdate("Transaction undone")).deleteTransaction(created.id);
            }
          });
        }).createTransaction(txn);
      },
      "Log Transaction"
    );
  }

  function completeAccountClose(acc) {
    const prev = { actualCloseDate: acc.actualCloseDate, closeDate: acc.closeDate, status: acc.status };
    openInterventionModal(
      "Mark Account as Closed",
      acc.accountName || acc.bank,
      `
        <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Actual Close Date</label>
        <input id="bv-iv-date" type="date" value="${todayISO()}" style="width:100%;margin-bottom:4px;" />
        <label class="bv-iv-check">
          <input id="bv-iv-inactive" type="checkbox" checked />
          <span>Also mark account status as Inactive</span>
        </label>
      `,
      (modal, close) => {
        const dt = modal.querySelector("#bv-iv-date").value || todayISO();
        const makeInactive = modal.querySelector("#bv-iv-inactive").checked;
        acc.actualCloseDate = dt;
        acc.closeDate = acc.closeDate || dt;
        if (makeInactive) acc.status = "inactive";
        google.script.run.withSuccessHandler(() => {
          close();
          if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
          showUndoToast("Account marked closed", () => {
            Object.assign(acc, prev);
            google.script.run.withSuccessHandler(() => syncAfterUpdate("Close undone")).updateAccount(acc);
          });
        }).updateAccount(acc);
      },
      "Mark Closed"
    );
  }

  function completeDirectDeposit(acc) {
    const prev = {
      directDepositRequired: acc.directDepositRequired,
      directDepositDeadline: acc.directDepositDeadline,
      directDepositManuallySatisfied: acc.directDepositManuallySatisfied,
      directDepositSatisfied: acc.directDepositSatisfied,
      directDepositSatisfiedDate: acc.directDepositSatisfiedDate,
    };
    let mode = "done"; // done | waive
    const modal = openInterventionModal(
      "Direct Deposit Requirement",
      acc.accountName || acc.bank,
      `
        <div class="bv-iv-choice-row">
          <button type="button" class="bv-iv-choice-btn active" data-mode="done">Completed / Verified</button>
          <button type="button" class="bv-iv-choice-btn" data-mode="waive">Not Necessary</button>
        </div>
        <div id="bv-iv-dd-date-wrap">
          <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Satisfied / Verified Date</label>
          <input id="bv-iv-date" type="date" value="${todayISO()}" style="width:100%;margin-bottom:0;" />
        </div>
        <p id="bv-iv-dd-note" style="display:none;color:var(--muted);font-size:13px;line-height:1.5;margin:4px 0 0;">
          This removes the direct deposit requirement and deadline from this account so it won't show in Upcoming Interventions again.
        </p>
      `,
      (m, close) => {
        const dt = m.querySelector("#bv-iv-date").value || todayISO();
        if (mode === "waive") {
          acc.directDepositRequired = 0;
          acc.directDepositDeadline = "";
        }
        acc.directDepositManuallySatisfied = true;
        acc.directDepositSatisfied = true;
        acc.directDepositSatisfiedDate = dt;
        google.script.run.withSuccessHandler(() => {
          close();
          if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
          showUndoToast(mode === "waive" ? "Direct deposit waived" : "Direct deposit marked complete", () => {
            Object.assign(acc, prev);
            google.script.run.withSuccessHandler(() => syncAfterUpdate("Change undone")).updateAccount(acc);
          });
        }).updateAccount(acc);
      },
      "Save"
    );
    const dateWrap = modal.querySelector("#bv-iv-dd-date-wrap");
    const note = modal.querySelector("#bv-iv-dd-note");
    modal.querySelectorAll(".bv-iv-choice-btn").forEach((b) => {
      b.onclick = () => {
        mode = b.dataset.mode;
        modal.querySelectorAll(".bv-iv-choice-btn").forEach((x) => x.classList.toggle("active", x === b));
        dateWrap.style.display = mode === "done" ? "" : "none";
        note.style.display = mode === "waive" ? "" : "none";
      };
    });
  }

  function completeFee(acc) {
    const prev = {
      feeManuallySatisfied: acc.feeManuallySatisfied,
      feeSatisfied: acc.feeSatisfied,
      feeSatisfiedDate: acc.feeSatisfiedDate,
      feeSatisfiedPeriod: acc.feeSatisfiedPeriod,
    };
    openInterventionModal(
      "Mark Fee Requirement Satisfied",
      acc.accountName || acc.bank,
      `
        <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Satisfied Date</label>
        <input id="bv-iv-date" type="date" value="${todayISO()}" style="width:100%;margin-bottom:6px;" />
        <p style="color:var(--muted);font-size:12.5px;margin:6px 0 0;">Marks the current fee cycle as manually satisfied and syncs with Fee Tracker.</p>
      `,
      (modal, close) => {
        const dt = modal.querySelector("#bv-iv-date").value || todayISO();
        acc.feeManuallySatisfied = true;
        acc.feeSatisfied = true;
        acc.feeSatisfiedDate = dt;
        acc.feeSatisfiedPeriod = null;
        google.script.run.withSuccessHandler(() => {
          close();
          if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
          showUndoToast("Fee marked satisfied", () => {
            Object.assign(acc, prev);
            google.script.run.withSuccessHandler(() => syncAfterUpdate("Fee update undone")).updateAccount(acc);
          });
        }).updateAccount(acc);
      },
      "Mark Satisfied"
    );
  }

  function completeTransfer(mt) {
    const prev = {
      manuallySatisfied: mt.manuallySatisfied,
      satisfied: mt.satisfied,
      satisfiedDate: mt.satisfiedDate,
      satisfiedPeriod: mt.satisfiedPeriod,
    };
    openInterventionModal(
      "Mark Transfer as Completed",
      `${mt.description || "Transfer"} (${mt.from} → ${mt.toName || mt.to})`,
      `
        <label style="display:block;font-size:12px;font-weight:600;color:var(--muted);margin:0 0 6px;">Completed Date</label>
        <input id="bv-iv-date" type="date" value="${todayISO()}" style="width:100%;margin-bottom:6px;" />
        <p style="color:var(--muted);font-size:12.5px;margin:6px 0 0;">Marks this cycle done and syncs with Planned Transfers.</p>
      `,
      (modal, close) => {
        const dt = modal.querySelector("#bv-iv-date").value || todayISO();
        mt.manuallySatisfied = true;
        mt.satisfied = true;
        mt.satisfiedDate = dt;
        mt.satisfiedPeriod = null;
        google.script.run.withSuccessHandler(() => {
          close();
          if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
          showUndoToast("Transfer marked completed", () => {
            Object.assign(mt, prev);
            google.script.run.withSuccessHandler(() => syncAfterUpdate("Transfer update undone")).updateMonthlyTransfer(mt);
          });
        }).updateMonthlyTransfer(mt);
      },
      "Mark Done"
    );
  }

  function buildInterventionActions(item) {
    const liveAcc = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    const liveMt = typeof monthlyTransfers !== "undefined" && Array.isArray(monthlyTransfers) ? monthlyTransfers : [];
    const acc = item.accountId ? liveAcc.find((a) => a.id === item.accountId) : null;
    const mt = item.transferId ? liveMt.find((t) => t.id === item.transferId) : null;
    const items = [];

    if (item.type === "Account Close" && acc) {
      items.push({ label: "Mark as Closed…", action: () => completeAccountClose(acc) });
      items.push({ label: "Quick-Log Deposit / Bonus…", action: () => quickLogTransaction(acc) });
      items.push({ label: "Copy Offer Summary", action: () => copyOfferSummary(acc) });
      items.push({ label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(acc.id) });
      items.push("---");
      items.push({
        label: "Remove Planned Close Date",
        danger: true,
        action: () => {
          const prev = { closeDate: acc.closeDate, planToClose: acc.planToClose };
          acc.closeDate = "";
          acc.planToClose = false;
          google.script.run.withSuccessHandler(() => {
            if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
            showUndoToast("Planned close date removed", () => {
              Object.assign(acc, prev);
              google.script.run.withSuccessHandler(() => syncAfterUpdate("Close date restored")).updateAccount(acc);
            });
          }).updateAccount(acc);
        },
      });
    } else if (item.type === "Direct Deposit" && acc) {
      items.push({ label: "Mark as Completed…", action: () => completeDirectDeposit(acc) });
      items.push({ label: "Quick-Log Deposit / Bonus…", action: () => quickLogTransaction(acc) });
      items.push({ label: "Copy Offer Summary", action: () => copyOfferSummary(acc) });
      items.push({ label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(acc.id) });
    } else if (item.type === "Fee" && acc) {
      items.push({ label: "Mark Fee Satisfied…", action: () => completeFee(acc) });
      items.push({ label: "Quick-Log Deposit / Bonus…", action: () => quickLogTransaction(acc) });
      items.push({ label: "Copy Offer Summary", action: () => copyOfferSummary(acc) });
      items.push({ label: "Edit Fee Requirement", action: () => typeof editFeeRequirement === "function" && editFeeRequirement(acc.id) });
      items.push({ label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(acc.id) });
      items.push("---");
      items.push({
        label: "Clear Fee Requirement",
        danger: true,
        action: () => window.bvClearFeeRequirement(acc),
      });
      if (item.isOverdue) {
        items.push("---");
        items.push({
          label: "Dismiss Overdue Fee",
          danger: true,
          action: () => {
            const prev = { feeOverdueDismissed: acc.feeOverdueDismissed, feeOverdueDismissedDate: acc.feeOverdueDismissedDate };
            const key = bvHiddenIvKey(item);
            acc.feeOverdueDismissed = true;
            acc.feeOverdueDismissedDate = todayISO();
            google.script.run.withSuccessHandler(() => {
              const cur = bvLoadHiddenIvs();
              if (!cur.includes(key)) { cur.push(key); bvSaveHiddenIvs(cur); }
              bvSyncHiddenInterventionsUI();
              if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
              showUndoToast("Overdue fee dismissed", () => {
                Object.assign(acc, prev);
                bvSaveHiddenIvs(bvLoadHiddenIvs().filter((k) => k !== key));
                google.script.run.withSuccessHandler(() => syncAfterUpdate("Alert restored")).updateAccount(acc);
              });
            }).updateAccount(acc);
          },
        });
      }
    } else if (item.type === "Transfer" && mt) {
      items.push({ label: "Mark Transfer Done…", action: () => completeTransfer(mt) });
      items.push({
        label: "Edit Transfer",
        action: () => {
          navigate("transfers", { allowAdvanced: true });
          if (typeof editMonthlyTransfer === "function") editMonthlyTransfer(mt.id);
        },
      });
      if (item.isOverdue) {
        items.push("---");
        items.push({
          label: "Dismiss Overdue Transfer",
          danger: true,
          action: () => {
            const prev = mt.overdueDismissed;
            const key = bvHiddenIvKey(item);
            mt.overdueDismissed = true;
            google.script.run.withSuccessHandler(() => {
              const cur = bvLoadHiddenIvs();
              if (!cur.includes(key)) { cur.push(key); bvSaveHiddenIvs(cur); }
              bvSyncHiddenInterventionsUI();
              if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
              showUndoToast("Overdue transfer dismissed", () => {
                mt.overdueDismissed = prev;
                bvSaveHiddenIvs(bvLoadHiddenIvs().filter((k) => k !== key));
                google.script.run.withSuccessHandler(() => syncAfterUpdate("Alert restored")).updateMonthlyTransfer(mt);
              });
            }).updateMonthlyTransfer(mt);
          },
        });
      }
    }
    if (items.length) items.push("---");
    items.push({
      label: "Hide from Upcoming",
      action: () => {
        const key = bvHiddenIvKey(item);
        const cur = bvLoadHiddenIvs();
        if (!cur.includes(key)) {
          cur.push(key);
          bvSaveHiddenIvs(cur);
        }
        bvSyncHiddenInterventionsUI();
        if (typeof showUndoToast === "function") {
          showUndoToast("Hidden from Upcoming Interventions", () => {
            bvSaveHiddenIvs(bvLoadHiddenIvs().filter((k) => k !== key));
            bvSyncHiddenInterventionsUI();
          });
        }
      },
    });
    return items;
  }

  function bvHiddenIvKey(item) {
    return `${item.type || ""}|${item.accountId || item.transferId || item.name || ""}|${item.dueDate || ""}`;
  }
  function bvLoadHiddenIvs() {
    try { return JSON.parse(localStorage.getItem("bvHiddenInterventions") || "[]") || []; } catch (_) { return []; }
  }
  function bvSaveHiddenIvs(arr) {
    try { localStorage.setItem("bvHiddenInterventions", JSON.stringify(arr)); } catch (_) {}
  }

  function bvSyncHiddenInterventionsUI() {
    const card = document.getElementById("upcoming-interventions-card");
    if (!card) return;
    const rows = Array.from(card.querySelectorAll(".bv-intervention-row"));
    const list = window.bvVisibleInterventions || [];
    const hidden = new Set(bvLoadHiddenIvs());
    let hiddenCount = 0;
    rows.forEach((row, idx) => {
      const item = list[idx];
      if (!item) return;
      const isHidden = hidden.has(bvHiddenIvKey(item));
      if (!row.dataset.bvOrigDisplay && row.style.display && row.style.display !== "none") {
        row.dataset.bvOrigDisplay = row.style.display;
      }
      row.style.display = isHidden ? "none" : (row.dataset.bvOrigDisplay || "flex");
      if (isHidden) hiddenCount++;
    });
    let btn = card.querySelector("#bv-iv-unhide-btn");
    if (hiddenCount > 0) {
      if (!btn) {
        const hdr = card.querySelector("h3") || card.firstElementChild;
        if (hdr) {
          btn = document.createElement("button");
          btn.id = "bv-iv-unhide-btn";
          btn.type = "button";
          btn.className = "btn";
          btn.style.cssText = "float:right;padding:4px 10px;font-size:11.5px;margin-top:-2px;";
          btn.onclick = (e) => {
            e.stopPropagation();
            bvSaveHiddenIvs([]);
            bvSyncHiddenInterventionsUI();
            if (typeof showToast === "function") showToast("All hidden interventions restored");
          };
          hdr.parentNode.insertBefore(btn, hdr);
        }
      }
      if (btn) btn.textContent = `Show ${hiddenCount} hidden`;
    } else if (btn) {
      btn.remove();
    }
  }

  function enhanceUpcomingInterventions() {
    if (activePage() !== "dashboard") return;
    const rows = document.querySelectorAll("#upcoming-interventions-card .bv-intervention-row");
    const list = window.bvVisibleInterventions || [];
    if (!rows.length || !list.length) return;
    bvSyncHiddenInterventionsUI();

    rows.forEach((row, idx) => {
      if (row.dataset.bvIvBound === "1") return;
      const item = list[idx];
      if (!item) return;
      row.dataset.bvIvBound = "1";

      row.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        showCtxMenu(e.clientX, e.clientY, buildInterventionActions(item));
      });

      const right = row.lastElementChild;
      if (right && !right.querySelector(".bv-row-menu-btn")) {
        const wrap = document.createElement("div");
        wrap.className = "bv-iv-right";
        while (right.firstChild) wrap.appendChild(right.firstChild);
        const more = document.createElement("button");
        more.type = "button";
        more.className = "bv-row-menu-btn";
        more.textContent = "⋯";
        more.title = "Mark done, edit, or dismiss (right-click)";
        more.onclick = (e) => {
          e.stopPropagation();
          const r = more.getBoundingClientRect();
          showCtxMenu(r.right - 200, r.bottom + 6, buildInterventionActions(item), more);
        };
        wrap.appendChild(more);
        right.appendChild(wrap);
      }
    });
  }

  // --- Right-click context menu on Account cards (Quick-Log + Copy Summary) ---
  function bvRefreshMediaCounts(cb) {
    if (!window.google || !google.script || !google.script.run) return;
    google.script.run.withSuccessHandler((counts) => {
      bvInboxCounts = counts && typeof counts === "object" ? counts : {};
      bvCountsLoaded = true;
      bvPaintAccountCardBadges();
      if (typeof cb === "function") cb(bvInboxCounts);
    }).bvInboxCountsByAccount();
  }

  function bvPaintAccountCardBadges() {
    if (!["dashboard", "accounts"].includes(activePage())) return;
    const liveAcc = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    document.querySelectorAll("#dash-grid .account-card, #bv-bank-grid .account-card").forEach((card) => {
      const nameEl = card.querySelector("strong");
      const title = nameEl ? nameEl.textContent.trim() : "";
      const acc = liveAcc.find((a) => (a.accountName || a.bank) === title);
      if (!acc) return;
      const count = bvInboxCounts[acc.id] || 0;
      let badge = card.querySelector(".bv-acc-media-badge");
      if (count <= 0) {
        if (badge) badge.remove();
        return;
      }
      if (!badge) {
        badge = document.createElement("button");
        badge.type = "button";
        badge.className = "bv-acc-media-badge";
        badge.title = "View attached screenshots";
        badge.onclick = (e) => {
          e.preventDefault();
          e.stopPropagation();
          bvOpenAccountScreenshots(acc.id);
        };
        if (nameEl && nameEl.parentElement) nameEl.insertAdjacentElement("afterend", badge);
        else card.appendChild(badge);
      }
      badge.textContent = `📎 ${count}`;
    });
  }

  function enhanceAccountCards() {
    if (!["dashboard", "accounts"].includes(activePage())) return;
    if (!bvCountsLoaded) bvRefreshMediaCounts();
    else bvPaintAccountCardBadges();
    const liveAcc = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    document.querySelectorAll("#dash-grid .account-card, #bv-bank-grid .account-card").forEach((card) => {
      if (card.dataset.bvAccCtx === "1") return;
      card.dataset.bvAccCtx = "1";
      card.title = "Click to edit · Right-click for Quick-Log or Copy Summary";
      card.addEventListener("contextmenu", (e) => {
        const nameEl = card.querySelector("strong");
        const title = nameEl ? nameEl.textContent.trim() : "";
        const acc = liveAcc.find((a) => (a.accountName || a.bank) === title);
        if (!acc) return;
        e.preventDefault();
        e.stopPropagation();
        showCtxMenu(e.clientX, e.clientY, [
          { label: "Quick-Log Deposit / Bonus…", action: () => quickLogTransaction(acc) },
          { label: "View Screenshots…", action: () => bvOpenAccountScreenshots(acc.id) },
          { label: "Copy Offer Summary", action: () => copyOfferSummary(acc) },
          { label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(acc.id) },
        ]);
      });
    });
  }

  // --- #4 Annual Tax Summary Card ---
  function enhanceAnnualTaxSummary() {
    if (activePage() !== "taxes") return;
    const rows = typeof bvIncomeRows !== "undefined" && Array.isArray(bvIncomeRows) ? bvIncomeRows : [];
    if (!rows.length) return;
    const content = document.getElementById("content");
    if (!content) return;
    const existing = document.getElementById("bv-tax-summary-grid");
    const sig = `${rows.length}_${rows.reduce((s, r) => s + (Number(r.countedIncome) || 0), 0)}`;
    if (existing && existing.dataset.sig === sig) return;
    if (existing) existing.remove();

    const byYear = {};
    rows.forEach((e) => {
      const y = e.taxYear || "Unassigned";
      if (!byYear[y]) byYear[y] = { received: 0, expected: 0, forms: {} };
      if (e.status === "Received") {
        const amt = Number(e.amount) || 0;
        byYear[y].received += amt;
        const form = (e.taxForm || "Unknown").startsWith("Other") ? "Other / None" : (e.taxForm || "Unknown");
        byYear[y].forms[form] = (byYear[y].forms[form] || 0) + amt;
      } else if (e.status === "Expected") {
        byYear[y].expected += Number(e.amount) || 0;
      }
    });

    const years = Object.keys(byYear).sort((a, b) => String(b).localeCompare(String(a)));
    const grid = document.createElement("div");
    grid.id = "bv-tax-summary-grid";
    grid.className = "bv-tax-summary-grid";
    grid.dataset.sig = sig;

    years.forEach((y) => {
      const d = byYear[y];
      const formRows = Object.entries(d.forms)
        .sort((a, b) => b[1] - a[1])
        .map(([f, val]) => `<div class="bv-tax-year-row"><span>${esc(f)}</span><strong>$${val.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}</strong></div>`)
        .join("");
      const expRow = d.expected > 0
        ? `<div class="bv-tax-year-row" style="margin-top:4px;padding-top:4px;border-top:1px dashed rgba(255,255,255,0.08);"><span>Expected</span><strong>$${d.expected.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}</strong></div>`
        : "";
      const card = document.createElement("div");
      card.className = "bv-tax-year-card";
      card.innerHTML = `
        <div class="bv-tax-year-head">
          <span class="bv-tax-year-label">${esc(y)} Tax Year</span>
          <span class="bv-tax-year-total">$${d.received.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}</span>
        </div>
        <div class="bv-tax-year-rows">${formRows || `<div class="bv-tax-year-row"><span>No received income</span><strong>$0.00</strong></div>`}${expRow}</div>
      `;
      grid.appendChild(card);
    });

    const toolbar = content.querySelector(".bv-dt-toolbar");
    if (toolbar) toolbar.insertAdjacentElement("afterend", grid);
    else content.appendChild(grid);
  }

  // --- #5 Re-eligibility Countdown Badges ---
  function enhanceReeligibilityCountdowns() {
    if (activePage() !== "reeligibility") return;
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    document.querySelectorAll("#reeligibility-body tr").forEach((tr) => {
      const td = tr.children[5]; // Re-eligible Date column
      if (!td || td.querySelector(".bv-elig-badge")) return;
      const text = td.textContent.trim();
      if (!text || text === "—") return;
      const _pm = text.match(/^(\d{4})-(\d{2})-(\d{2})$/);
      const parsed = _pm ? new Date(Number(_pm[1]), Number(_pm[2]) - 1, Number(_pm[3])) : new Date(text);
      if (isNaN(parsed.getTime())) return;
      parsed.setHours(0, 0, 0, 0);
      const diff = Math.round((parsed - today) / 86400000);
      const badge = document.createElement("span");
      if (diff <= 0) {
        badge.className = "bv-elig-badge bv-elig-now";
        badge.textContent = "Eligible now";
      } else if (diff <= 60) {
        badge.className = "bv-elig-badge bv-elig-soon";
        badge.textContent = `In ${diff}d`;
      } else {
        const mo = Math.round(diff / 30);
        badge.className = "bv-elig-badge bv-elig-later";
        badge.textContent = `In ~${mo} mo`;
      }
      td.appendChild(badge);
    });
  }

  // ============================================================================
  // Screenshot Inbox / Pending Banking Entries Dropzone
  // ============================================================================
  function updateInboxBadge(items) {
    const b = document.getElementById("bv-inbox-count");
    const pendingCount = (items || []).filter((i) => !i.done).length;
    if (b) b.textContent = pendingCount > 0 ? String(pendingCount) : "";
    const mb = document.getElementById("bv-mobile-inbox-badge");
    if (mb) {
      mb.textContent = pendingCount > 0 ? String(pendingCount) : "";
      mb.classList.toggle("show", pendingCount > 0);
    }
  }

  function refreshInboxBadge() {
    if (!window.google || !google.script || !google.script.run) return;
    google.script.run.withSuccessHandler((items) => {
      bvInboxItems = items || [];
      updateInboxBadge(bvInboxItems);
    }).bvInboxList();
  }

  function bvCloseShotPicker() {
    if (bvActiveShotPicker) { bvActiveShotPicker.remove(); bvActiveShotPicker = null; }
  }
  document.addEventListener("click", (e) => {
    if (bvActiveShotPicker && !bvActiveShotPicker.contains(e.target) && !e.target.closest(".bv-shot-assign-btn")) {
      bvCloseShotPicker();
    }
  });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") bvCloseShotPicker(); });

  function bvGetBankAccountsGrouped() {
    const live = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    const banks = live.filter((a) => !a.portalOfferId && a.recordKind !== "legacyPortal");
    const active = banks.filter((a) => a.status === "active").sort((a, b) => String(a.accountName || a.bank || "").localeCompare(String(b.accountName || b.bank || "")));
    const inactive = banks.filter((a) => a.status !== "active").sort((a, b) => String(a.accountName || a.bank || "").localeCompare(String(b.accountName || b.bank || "")));
    return { all: banks, active, inactive };
  }

  function bvAccountDisplayName(accId) {
    const live = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    const acc = live.find((a) => a.id === accId);
    return acc ? (acc.accountName || acc.bank || accId) : accId;
  }

  function bvFormatShotDate(dtStr) {
    const s = String(dtStr || "").trim();
    const m = s.match(/^(\d{4})-(\d{2})-(\d{2})(?:[\sT]+(\d{2}):(\d{2}))?/);
    if (!m) return s || "Unknown date";
    const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const mo = months[Math.max(0, Math.min(11, parseInt(m[2], 10) - 1))];
    const day = parseInt(m[3], 10);
    if (!m[4]) return `${mo} ${day}, ${m[1]}`;
    let hr = parseInt(m[4], 10);
    const ampm = hr >= 12 ? "PM" : "AM";
    hr = hr % 12 || 12;
    return `${mo} ${day}, ${m[1]} · ${hr}:${m[5]} ${ampm}`;
  }

  function bvShotMonthLabel(dtStr) {
    const m = String(dtStr || "").match(/^(\d{4})-(\d{2})/);
    if (!m) return "Undated";
    const months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    return `${months[Math.max(0, Math.min(11, parseInt(m[2], 10) - 1))]} ${m[1]}`;
  }

  function bvToDateTimeLocalVal(dtStr) {
    const m = String(dtStr || "").match(/^(\d{4}-\d{2}-\d{2})(?:[\sT]+(\d{2}:\d{2}))?/);
    if (!m) return "";
    return `${m[1]}T${m[2] || "12:00"}`;
  }

  function bvOpenAccountScreenshots(accId) {
    if (!accId || typeof editAccount !== "function") return;
    bvInboxOpen = false;
    editAccount(accId);
    setTimeout(() => {
      injectAccountScreenshotsSection();
      if (typeof window.bvAccOpenSection === "function") window.bvAccOpenSection("screenshots");
      const sec = document.querySelector('[data-bv-acc-section="screenshots"]');
      if (sec) sec.scrollIntoView({ behavior: "smooth", block: "start" });
    }, 60);
  }

  function bvRenderDateRow(item, onUpdated) {
    const row = document.createElement("div");
    row.className = "bv-shot-date-row";
    const effective = item.capturedAt || item.createdAt || "";
    const isManual = item.dateSource === "manual";
    const isExif = item.dateSource === "exif";
    const tag = isManual ? "Edited" : (isExif ? "Original" : "Imported");
    const tip = `Screenshot date: ${effective || "unknown"}\nImported: ${item.createdAt || "unknown"}\nClick to edit date`;

    const drawRead = () => {
      row.innerHTML = "";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "bv-shot-date-btn";
      btn.title = tip;
      btn.innerHTML = `<span>${esc(bvFormatShotDate(effective))}</span><span class="bv-shot-date-tag">${tag}</span>`;
      btn.onclick = (e) => {
        e.stopPropagation();
        row.innerHTML = "";
        const inp = document.createElement("input");
        inp.type = "datetime-local";
        inp.className = "bv-shot-date-input";
        inp.value = bvToDateTimeLocalVal(effective);
        const save = () => {
          const val = (inp.value || "").replace("T", " ").slice(0, 16);
          if (!val || val === effective) { drawRead(); return; }
          google.script.run.withSuccessHandler((res) => {
            if (res && res.ok) {
              item.capturedAt = res.capturedAt;
              item.dateSource = res.dateSource;
              if (typeof showToast === "function") showToast("Screenshot date updated");
              if (typeof onUpdated === "function") onUpdated();
            }
            drawRead();
          }).bvInboxUpdateDate(item.id, val);
        };
        inp.onkeydown = (ev) => {
          if (ev.key === "Enter") { ev.preventDefault(); save(); }
          if (ev.key === "Escape") drawRead();
        };
        inp.onblur = save;
        row.appendChild(inp);
        inp.focus();
      };
      row.appendChild(btn);
      if (item.done && item.doneAt) {
        const doneEl = document.createElement("span");
        doneEl.style.fontSize = "11px";
        doneEl.textContent = `Done ${item.doneAt.slice(5, 10)}`;
        row.appendChild(doneEl);
      }
    };
    drawRead();
    return row;
  }

  function bvOpenAccountPicker(anchorEl, item, onChanged) {
    bvCloseShotPicker();
    const pop = document.createElement("div");
    pop.className = "bv-shot-picker-pop";
    pop.innerHTML = `
      <input type="text" class="bv-shot-picker-search" placeholder="Search accounts…" />
      <div class="bv-shot-picker-list"></div>
    `;
    document.body.appendChild(pop);
    bvActiveShotPicker = pop;

    const search = pop.querySelector(".bv-shot-picker-search");
    const list = pop.querySelector(".bv-shot-picker-list");
    const { active, inactive } = bvGetBankAccountsGrouped();

    const draw = () => {
      const q = (search.value || "").trim().toLowerCase();
      const selected = new Set(Array.isArray(item.accountIds) ? item.accountIds : []);
      list.innerHTML = "";
      const addGroup = (label, arr) => {
        const filtered = arr.filter((a) => !q || String(a.accountName || a.bank || "").toLowerCase().includes(q));
        if (!filtered.length) return;
        const g = document.createElement("div");
        g.className = "bv-shot-picker-group";
        g.textContent = `${label} (${filtered.length})`;
        list.appendChild(g);
        filtered.forEach((a) => {
          const lbl = document.createElement("label");
          lbl.className = "bv-shot-picker-row";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = selected.has(a.id);
          cb.onchange = () => {
            const next = new Set(Array.isArray(item.accountIds) ? item.accountIds : []);
            if (cb.checked) next.add(a.id);
            else next.delete(a.id);
            const nextArr = Array.from(next);
            item.accountIds = nextArr;
            google.script.run.withSuccessHandler(() => {
              bvRefreshMediaCounts();
              if (typeof onChanged === "function") onChanged();
            }).bvInboxUpdateAccounts(item.id, nextArr);
          };
          const nm = document.createElement("span");
          nm.textContent = a.accountName || a.bank || a.id;
          lbl.appendChild(cb);
          lbl.appendChild(nm);
          list.appendChild(lbl);
        });
      };
      addGroup("Active Accounts", active);
      addGroup("Inactive Accounts", inactive);
      if (!list.children.length) {
        list.innerHTML = `<div style="padding:10px;font-size:12px;color:var(--muted);text-align:center;">No matching accounts.</div>`;
      }
    };
    search.addEventListener("input", draw);
    draw();

    const r = anchorEl.getBoundingClientRect();
    const pr = pop.getBoundingClientRect();
    const left = Math.max(8, Math.min(r.left, window.innerWidth - pr.width - 12));
    const top = r.bottom + pr.height + 12 > window.innerHeight ? Math.max(8, r.top - pr.height - 6) : r.bottom + 6;
    pop.style.left = left + "px";
    pop.style.top = top + "px";
    setTimeout(() => search.focus(), 20);
  }

  function bvRenderAccountChipPicker(item, onChanged) {
    const wrap = document.createElement("div");
    wrap.className = "bv-shot-chips";
    const live = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
    const draw = () => {
      wrap.innerHTML = "";
      const ids = Array.isArray(item.accountIds) ? item.accountIds : [];
      ids.forEach((aid) => {
        const acc = live.find((a) => a.id === aid);
        const chip = document.createElement("span");
        chip.className = "bv-shot-chip" + (acc && acc.status !== "active" ? " is-inactive" : "");
        const nm = document.createElement("span");
        nm.className = "bv-shot-chip-name";
        nm.textContent = acc ? (acc.accountName || acc.bank || aid) : aid;
        nm.title = "Open account screenshots";
        nm.onclick = (e) => { e.stopPropagation(); if (acc) bvOpenAccountScreenshots(acc.id); };
        const x = document.createElement("button");
        x.type = "button";
        x.className = "bv-shot-chip-x";
        x.textContent = "×";
        x.title = "Unassign account";
        x.onclick = (e) => {
          e.stopPropagation();
          const nextArr = (Array.isArray(item.accountIds) ? item.accountIds : []).filter((id) => id !== aid);
          item.accountIds = nextArr;
          google.script.run.withSuccessHandler(() => {
            bvRefreshMediaCounts();
            draw();
            if (typeof onChanged === "function") onChanged();
          }).bvInboxUpdateAccounts(item.id, nextArr);
        };
        chip.appendChild(nm);
        chip.appendChild(x);
        wrap.appendChild(chip);
      });
      const addBtn = document.createElement("button");
      addBtn.type = "button";
      addBtn.className = "bv-shot-assign-btn";
      addBtn.textContent = ids.length ? "+ Tag" : "+ Assign account";
      addBtn.onclick = (e) => {
        e.stopPropagation();
        bvOpenAccountPicker(addBtn, item, () => {
          draw();
          if (typeof onChanged === "function") onChanged();
        });
      };
      wrap.appendChild(addBtn);
    };
    draw();
    return wrap;
  }

  function injectInboxNav() {
    const nav = document.querySelector(".sidebar .nav");
    if (!nav) return;
    if (!document.getElementById("bv-nav-inbox")) {
      window.__bvOpenInbox = openInboxPage;
      const item = document.createElement("div");
      item.id = "bv-nav-inbox";
      item.className = "nav-item";
      item.setAttribute("onclick", "window.__bvOpenInbox && window.__bvOpenInbox()");
      item.innerHTML = `📥 Media &amp; Inbox <span id="bv-inbox-count" class="bv-inbox-badge"></span>`;
      const first = nav.firstElementChild;
      if (first && first.nextSibling) nav.insertBefore(item, first.nextSibling);
      else nav.appendChild(item);
      refreshInboxBadge();
    }
  }

  function bvFormatBytes(bytes) {
    const b = Math.max(0, Number(bytes) || 0);
    if (b >= 1048576) return (b / 1048576).toFixed(b >= 10485760 ? 0 : 1) + " MB";
    if (b >= 1024) return Math.round(b / 1024) + " KB";
    return b + " B";
  }

  function bvOpenFolder(which) {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (!window.google || !google.script || !google.script.run || !google.script.run.bvOpenStorageFolder) return;
    google.script.run.withSuccessHandler((res) => {
      if (res && !res.ok && typeof showToast === "function") showToast(res.error || "Could not open folder");
    }).withFailureHandler((e) => {
      if (typeof showToast === "function") showToast("Could not open folder: " + (e && e.message ? e.message : e));
    }).bvOpenStorageFolder(which);
  }

  function bvRefreshStorageButton() {
    // Storage summary now lives in Settings -> Storage Folders (keeps Media & Inbox header clean)
    const info = document.getElementById("bv-settings-storage-meta");
    if (!info || window.__bvOfflineApp || window.__bvScriptable) return;
    if (!window.google || !google.script || !google.script.run || !google.script.run.bvInboxStorageStats) return;
    google.script.run.withSuccessHandler((st) => {
      if (!info.isConnected || !st) return;
      const thumbStr = bvFormatBytes(st.allProfilesThumbBytes || st.thumbBytes || 0);
      const count = Number(st.allProfilesTotalCount || st.totalCount || 0);
      const trashN = Number(st.mediaTrashCount || 0);
      const hasScriptable = !!(window.__bvPlatformInfo && window.__bvPlatformInfo.scriptableDetected);
      const mirrorBtn = document.getElementById("bv-open-scriptable-thumbs");
      if (mirrorBtn) mirrorBtn.style.display = hasScriptable ? "inline-flex" : "none";
      info.textContent = `${count} screenshot preview${count === 1 ? "" : "s"} (900px) · ${thumbStr} local` +
        (hasScriptable ? " + mirrored to iPhone Scriptable." : ".") +
        (trashN > 0 ? ` (${trashN} retired full-res file${trashN === 1 ? "" : "s"} waiting in iCloud media_trash.)` : "");
      const trashBtn = document.getElementById("bv-open-icloud-trash");
      if (trashBtn) trashBtn.style.display = trashN > 0 ? "inline-flex" : "none";
    }).bvInboxStorageStats();
  }

  function openInboxLightbox(item) {
    const existing = document.getElementById("bv-note-modal");
    if (existing) existing.remove();
    const isDesktop = !(window.__bvOfflineApp || window.__bvScriptable);
    const accNames = (Array.isArray(item.accountIds) ? item.accountIds : []).map(bvAccountDisplayName);
    const metaParts = [
      bvFormatShotDate(item.capturedAt || item.createdAt),
      item.createdAt && item.capturedAt && item.capturedAt !== item.createdAt ? `Imported ${item.createdAt}` : null,
      accNames.length ? `Accounts: ${accNames.join(", ")}` : null,
    ].filter(Boolean);
    const wrap = document.createElement("div");
    wrap.id = "bv-note-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" style="width:min(920px,94vw);max-height:90vh;">
        <div class="bv-note-modal-head">
          <h3>${esc(item.note ? item.note.slice(0, 60) : (item.originalName || "Screenshot"))}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body bv-lb-stage" id="bv-lb-stage">
          <img id="bv-lb-img" class="bv-lb-img" ${item.thumbKey ? `data-bv-thumb="${esc(item.thumbKey)}" ` : ""}src="${item.dataUrl}" alt="Screenshot" draggable="false" />
        </div>
        <div class="bv-note-modal-foot" style="justify-content:space-between;gap:12px;flex-wrap:wrap;">
          <span style="font-size:12.5px;color:var(--muted);">${esc(metaParts.join(" · "))}</span>
          <div style="display:flex;align-items:center;gap:10px;">
            ${isDesktop ? `<button type="button" class="bv-lb-zoom-pill" id="bv-lb-zoom-pill" title="Click to reset zoom (or press Escape)">100%</button>` : (item.readOnlyArchive ? `<span class="bv-lb-status-pill">☁ Read-only preview</span>` : "")}
            <button type="button" class="btn btn-primary" id="bv-lb-close">Done</button>
          </div>
        </div>
      </div>
    `;
    const stage = wrap.querySelector("#bv-lb-stage");
    const imgEl = wrap.querySelector("#bv-lb-img");
    const zoomPill = wrap.querySelector("#bv-lb-zoom-pill");

    let closed = false;
    let scale = 1;
    let tx = 0;
    let ty = 0;
    let dragging = false;
    let dragStartX = 0;
    let dragStartY = 0;
    let dragOrigTx = 0;
    let dragOrigTy = 0;
    let sawWheelPinch = false;
    let gestureStartScale = 1;

    const clampPan = () => {
      if (scale <= 1.001) { tx = 0; ty = 0; return; }
      const sRect = stage.getBoundingClientRect();
      const baseW = imgEl.offsetWidth || sRect.width;
      const baseH = imgEl.offsetHeight || sRect.height;
      const maxX = Math.max(0, (baseW * scale - sRect.width) / 2 + 40);
      const maxY = Math.max(0, (baseH * scale - sRect.height) / 2 + 40);
      tx = Math.max(-maxX, Math.min(maxX, tx));
      ty = Math.max(-maxY, Math.min(maxY, ty));
    };

    const applyTransform = (animate) => {
      imgEl.style.transition = animate ? "transform 0.2s cubic-bezier(0.16, 1, 0.3, 1)" : "none";
      imgEl.style.transform = `translate3d(${tx}px, ${ty}px, 0) scale(${scale})`;
      const zoomed = scale > 1.02;
      stage.classList.toggle("is-zoomed", zoomed);
      if (zoomPill) {
        if (zoomed) {
          zoomPill.textContent = `${scale.toFixed(1)}× · Esc to reset`;
          zoomPill.classList.add("is-active");
        } else {
          zoomPill.textContent = "Pinch or double-click to zoom";
          zoomPill.classList.remove("is-active");
        }
      }
    };

    const resetZoom = (animate) => {
      scale = 1;
      tx = 0;
      ty = 0;
      applyTransform(animate !== false);
    };

    const zoomAt = (nextScale, clientX, clientY, animate) => {
      const clamped = Math.max(1, Math.min(4, nextScale));
      if (clamped <= 1.01) { resetZoom(animate); return; }
      const sRect = stage.getBoundingClientRect();
      const ox = clientX - (sRect.left + sRect.width / 2);
      const oy = clientY - (sRect.top + sRect.height / 2);
      const ratio = clamped / scale;
      tx = ox - (ox - tx) * ratio;
      ty = oy - (oy - ty) * ratio;
      scale = clamped;
      clampPan();
      applyTransform(animate);
    };

    const onKey = (e) => {
      if (e.key === "Escape" || e.key === "Esc" || e.keyCode === 27) {
        e.preventDefault();
        e.stopPropagation();
        if (isDesktop && scale > 1.02) resetZoom(true);
        else close();
      }
    };

    const close = () => {
      if (closed) return;
      closed = true;
      window.removeEventListener("keydown", onKey, true);
      if (isDesktop) {
        window.removeEventListener("pointermove", onPanMove);
        window.removeEventListener("pointerup", onPanUp);
        window.removeEventListener("pointercancel", onPanUp);
      }
      wrap.remove();
    };

    const onPanMove = (e) => {
      if (!dragging) return;
      tx = dragOrigTx + (e.clientX - dragStartX);
      ty = dragOrigTy + (e.clientY - dragStartY);
      clampPan();
      applyTransform(false);
    };

    const onPanUp = () => {
      if (!dragging) return;
      dragging = false;
      stage.classList.remove("is-panning");
    };

    // Mac-only trackpad pinch, double-click zoom & drag-to-pan (keeps mobile iOS scrolling untouched)
    if (isDesktop) {
      applyTransform(false);
      if (zoomPill) zoomPill.onclick = () => resetZoom(true);

      stage.addEventListener("dblclick", (e) => {
        e.preventDefault();
        e.stopPropagation();
        if (scale > 1.02) resetZoom(true);
        else zoomAt(2.25, e.clientX, e.clientY, true);
      });

      stage.addEventListener("wheel", (e) => {
        if (e.ctrlKey || e.metaKey) {
          e.preventDefault();
          e.stopPropagation();
          sawWheelPinch = true;
          const factor = Math.exp(-e.deltaY * 0.012);
          zoomAt(scale * factor, e.clientX, e.clientY, false);
        } else if (scale > 1.02) {
          e.preventDefault();
          e.stopPropagation();
          tx -= e.deltaX;
          ty -= e.deltaY;
          clampPan();
          applyTransform(false);
        }
      }, { passive: false });

      stage.addEventListener("gesturestart", (e) => {
        e.preventDefault();
        gestureStartScale = scale;
      }, { passive: false });

      stage.addEventListener("gesturechange", (e) => {
        e.preventDefault();
        if (sawWheelPinch) return;
        const rect = stage.getBoundingClientRect();
        zoomAt(gestureStartScale * (e.scale || 1), rect.left + rect.width / 2, rect.top + rect.height / 2, false);
      }, { passive: false });

      stage.addEventListener("pointerdown", (e) => {
        if (e.button !== 0 || scale <= 1.02) return;
        e.preventDefault();
        dragging = true;
        dragStartX = e.clientX;
        dragStartY = e.clientY;
        dragOrigTx = tx;
        dragOrigTy = ty;
        stage.classList.add("is-panning");
      });
      window.addEventListener("pointermove", onPanMove);
      window.addEventListener("pointerup", onPanUp);
      window.addEventListener("pointercancel", onPanUp);
    }

    window.addEventListener("keydown", onKey, true);
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(); });
    wrap.querySelector(".bv-acc-close").onclick = close;
    wrap.querySelector("#bv-lb-close").onclick = close;
    document.body.appendChild(wrap);

    if (item.readOnlyArchive && item.thumbName && typeof window.__bvRequestThumb === "function") {
      window.__bvRequestThumb(item.profileId || "default", item.thumbName);
    }
  }

  function saveInboxFile(file, opts) {
    if (!file || !file.type.startsWith("image/")) {
      if (typeof showToast === "function") showToast("Drop or paste an image screenshot");
      return;
    }
    const o = opts || {};
    const reader = new FileReader();
    reader.onload = () => {
      const payload = { dataUrl: reader.result, originalName: file.name || "Pasted screenshot", note: o.note || "" };
      if (Array.isArray(o.accountIds) && o.accountIds.length) payload.accountIds = o.accountIds;
      google.script.run.withSuccessHandler(() => {
        if (typeof showToast === "function") showToast(o.accountIds && o.accountIds.length ? "Screenshot attached to account" : "Saved to Inbox");
        bvRefreshMediaCounts();
        if (typeof o.onDone === "function") o.onDone();
        else if (bvInboxOpen) openInboxPage();
        else refreshInboxBadge();
      }).withFailureHandler((e) => {
        if (typeof showToast === "function") showToast("Save failed: " + e.message);
      }).bvInboxSave(payload);
    };
    reader.readAsDataURL(file);
  }

  function openInboxPage() {
    bvInboxOpen = true;
    bvCleanupStalePageArtifacts("inbox");
    document.querySelectorAll(".nav-item").forEach((el) => el.classList.toggle("active", el.id === "bv-nav-inbox"));
    bvSyncNavPill();
    bvSyncMobileNavState("inbox");
    const content = document.getElementById("content");
    if (!content) return;
    const isMobileOffline = !!(window.__bvOfflineApp || window.__bvScriptable);

    const { active, inactive } = bvGetBankAccountsGrouped();
    const accOpts = [
      `<option value="all"${bvInboxAccountFilter === "all" ? " selected" : ""}>All Accounts</option>`,
      `<option value="unassigned"${bvInboxAccountFilter === "unassigned" ? " selected" : ""}>Unassigned Only</option>`,
    ];
    if (active.length) {
      accOpts.push(`<optgroup label="Active Accounts">`);
      active.forEach((a) => accOpts.push(`<option value="${esc(a.id)}"${bvInboxAccountFilter === a.id ? " selected" : ""}>${esc(a.accountName || a.bank || a.id)}</option>`));
      accOpts.push(`</optgroup>`);
    }
    if (inactive.length) {
      accOpts.push(`<optgroup label="Inactive Accounts">`);
      inactive.forEach((a) => accOpts.push(`<option value="${esc(a.id)}"${bvInboxAccountFilter === a.id ? " selected" : ""}>${esc(a.accountName || a.bank || a.id)}</option>`));
      accOpts.push(`</optgroup>`);
    }

    content.innerHTML = `
      <div class="header bv-inbox-header">
        <div class="bv-inbox-head-title">
          <div class="page-title">Media &amp; Inbox</div>
          ${isMobileOffline ? "" : `<span id="bv-inbox-sync-status" class="bv-inbox-sync-sub">${esc(bvLastSyncLabel)}</span>`}
        </div>
        <div class="bv-inbox-head-actions">
          ${isMobileOffline ? "" : `<button type="button" class="btn" id="bv-inbox-sync-btn" title="Check iCloud now for new photos or edits">↻ Sync</button>`}
          <button type="button" class="btn" onclick="typeof newAccount==='function'&&newAccount()">+ Account</button>
          <button type="button" class="btn" onclick="if(typeof navigate==='function'){navigate('taxes',{allowAdvanced:true});setTimeout(function(){if(typeof bvIncomeEdit==='function')bvIncomeEdit();},40);}">+ Add Income</button>
          <button type="button" class="btn btn-primary" id="bv-inbox-upload-btn">+ Add Screenshot</button>
        </div>
      </div>
      <div class="bv-inbox-dropzone bv-drop-slim" id="bv-inbox-drop">
        <div class="bv-drop-slim-main">
          <strong>Drop or paste (⌘V) screenshots here</strong>
          <span>Click to browse · Sorted by original screenshot date</span>
        </div>
        <span class="bv-drop-slim-cta">Upload</span>
        <input type="file" id="bv-inbox-file" accept="image/*" multiple style="display:none;" />
      </div>
      <div class="bv-media-toolbar bv-inbox-unified-toolbar">
        <div class="bv-dt-toggle-group bv-inbox-tabs" id="bv-inbox-tabs">
          <button type="button" class="bv-dt-toggle-btn${bvInboxFilter === "pending" ? " active" : ""}" data-f="pending">Pending</button>
          <button type="button" class="bv-dt-toggle-btn${bvInboxFilter === "completed" ? " active" : ""}" data-f="completed">Completed</button>
          <button type="button" class="bv-dt-toggle-btn${bvInboxFilter === "all" ? " active" : ""}" data-f="all">All</button>
        </div>
        <input type="text" class="bv-dt-inline-search" id="bv-inbox-search" placeholder="Search notes, accounts, or dates…" value="${esc(bvInboxSearch)}" />
        <select class="bv-media-select" id="bv-inbox-acc-sel">${accOpts.join("")}</select>
      </div>
      <div id="bv-inbox-results"></div>
    `;

    const drop = document.getElementById("bv-inbox-drop");
    const fileInput = document.getElementById("bv-inbox-file");
    drop.onclick = () => fileInput.click();
    document.getElementById("bv-inbox-upload-btn").onclick = () => fileInput.click();
    const syncBtn = document.getElementById("bv-inbox-sync-btn");
    if (syncBtn) {
      syncBtn.onclick = () => {
        syncBtn.disabled = true;
        bvRunSyncPoll(true, () => { syncBtn.disabled = false; });
      };
    }
    const targetAccountIds = () => (bvInboxAccountFilter !== "all" && bvInboxAccountFilter !== "unassigned" ? [bvInboxAccountFilter] : []);
    fileInput.onchange = () => {
      const targetIds = targetAccountIds();
      Array.from(fileInput.files || []).forEach((f) => saveInboxFile(f, { accountIds: targetIds, onDone: () => openInboxPage() }));
      fileInput.value = "";
    };
    drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("dragover"); });
    drop.addEventListener("dragleave", () => drop.classList.remove("dragover"));
    drop.addEventListener("drop", (e) => {
      e.preventDefault();
      drop.classList.remove("dragover");
      const targetIds = targetAccountIds();
      Array.from(e.dataTransfer.files || []).forEach((f) => saveInboxFile(f, { accountIds: targetIds, onDone: () => openInboxPage() }));
    });

    const syncTabLabelsAndThumb = () => {
      const pendingN = bvInboxItems.filter((i) => !i.done).length;
      const doneN = bvInboxItems.length - pendingN;
      const totalN = bvInboxItems.length;
      document.querySelectorAll("#bv-inbox-tabs button").forEach((b) => {
        const f = b.dataset.f;
        if (f === "pending") b.textContent = `Pending (${pendingN})`;
        else if (f === "completed") b.textContent = `Completed (${doneN})`;
        else b.textContent = `All (${totalN})`;
        b.classList.toggle("active", f === bvInboxFilter);
      });
      if (typeof bvSyncSegThumbs === "function") bvSyncSegThumbs();
    };

    const drawGrid = () => {
      const host = document.getElementById("bv-inbox-results");
      if (!host) return;
      const q = (bvInboxSearch || "").trim().toLowerCase();
      const sorted = bvInboxItems.slice().sort((a, b) =>
        String(b.capturedAt || b.createdAt || "").localeCompare(String(a.capturedAt || a.createdAt || ""))
      );
      const filtered = sorted.filter((it) => {
        if (bvInboxFilter === "pending" && it.done) return false;
        if (bvInboxFilter === "completed" && !it.done) return false;
        const ids = Array.isArray(it.accountIds) ? it.accountIds : [];
        if (bvInboxAccountFilter === "unassigned" && ids.length) return false;
        if (bvInboxAccountFilter !== "all" && bvInboxAccountFilter !== "unassigned" && !ids.includes(bvInboxAccountFilter)) return false;
        if (q) {
          const hay = [it.note, it.originalName, it.capturedAt, it.createdAt, ...ids.map(bvAccountDisplayName)].join(" ").toLowerCase();
          if (!hay.includes(q)) return false;
        }
        return true;
      });
      if (!filtered.length) {
        let emptyMsg = "No screenshots match the current filters.";
        if (!bvInboxItems.length) emptyMsg = "No screenshots yet — drop or paste one above.";
        else if (!q && bvInboxAccountFilter === "all" && bvInboxFilter === "pending") emptyMsg = "Inbox is clear — nothing pending to enter.";
        else if (!q && bvInboxAccountFilter === "all" && bvInboxFilter === "completed") emptyMsg = "No completed screenshots yet.";
        host.innerHTML = `<p style="color:var(--muted);text-align:center;padding:28px 0;">${esc(emptyMsg)}</p>`;
        return;
      }
      host.innerHTML = "";
      let curMonth = null;
      let grid = null;
      filtered.forEach((it) => {
        const ml = bvShotMonthLabel(it.capturedAt || it.createdAt);
        if (ml !== curMonth) {
          curMonth = ml;
          const h = document.createElement("div");
          h.className = "bv-media-month";
          h.textContent = ml;
          host.appendChild(h);
          grid = document.createElement("div");
          grid.className = "bv-media-grid";
          host.appendChild(grid);
        }
        const isRO = !!it.readOnlyArchive;
        const card = document.createElement("div");
        card.className = "bv-media-card" + (it.done ? " is-done" : "") + (isRO ? " is-readonly" : "");
        const roAccNames = isRO ? (Array.isArray(it.accountIds) ? it.accountIds : []) : [];
        card.innerHTML = `
          <div class="bv-inbox-thumb-wrap">
            <img ${it.thumbKey ? `data-bv-thumb="${esc(it.thumbKey)}" ` : ""}src="${it.dataUrl}" alt="${it.done ? "Completed screenshot" : "Pending screenshot"}" />
            <span class="bv-shot-status-pill${it.done ? " is-done" : " is-pending"}">${it.done ? "Done ✓" : "Pending"}</span>
          </div>
          <div class="bv-media-card-body">
            <div class="bv-shot-date-slot"></div>
            <textarea class="bv-inbox-note" rows="2" ${isRO ? "readonly" : ""} placeholder="${isRO ? "No note" : "What needs to be added or updated?"}">${esc(it.note || "")}</textarea>
            <div class="bv-shot-chips-slot"></div>
            <div class="bv-inbox-actions bv-media-card-actions">
              ${isRO
                ? `<span class="bv-shot-ro-label">☁ Read-only archive · Edit on Mac</span>`
                : (it.done
                  ? `<button type="button" class="btn" data-act="restore">↩ Undo / Pending</button>
                     <button type="button" class="btn bv-acc-button-danger" style="margin-left:auto;" data-act="del">Delete</button>`
                  : `<button type="button" class="btn" data-act="acc">+ Account</button>
                     <button type="button" class="btn" data-act="txn">+ Txn</button>
                     <button type="button" class="btn" data-act="inc">+ Income</button>
                     <button type="button" class="btn bv-inbox-done-btn" data-act="done">Done ✓</button>`)}
            </div>
          </div>
        `;
        card.querySelector(".bv-inbox-thumb-wrap").onclick = () => openInboxLightbox(it);
        if (isRO) {
          const dSlot = card.querySelector(".bv-shot-date-slot");
          dSlot.innerHTML = `<div class="bv-shot-date-row"><span class="bv-shot-ro-date">${esc(bvFormatShotDate(it.capturedAt || it.createdAt))}</span></div>`;
          const cSlot = card.querySelector(".bv-shot-chips-slot");
          if (roAccNames.length) {
            const cw = document.createElement("div");
            cw.className = "bv-shot-chips";
            roAccNames.forEach((aid) => {
              const sp = document.createElement("span");
              sp.className = "bv-shot-chip";
              sp.textContent = bvAccountDisplayName(aid);
              cw.appendChild(sp);
            });
            cSlot.appendChild(cw);
          }
          if (it.thumbName && typeof window.__bvRequestThumb === "function") {
            window.__bvRequestThumb(it.profileId || "default", it.thumbName);
          }
        } else {
          card.querySelector(".bv-shot-date-slot").appendChild(bvRenderDateRow(it, () => {
            syncTabLabelsAndThumb();
            drawGrid();
          }));
          card.querySelector(".bv-shot-chips-slot").appendChild(bvRenderAccountChipPicker(it, () => {
            if (bvInboxAccountFilter !== "all") drawGrid();
          }));
          const noteEl = card.querySelector(".bv-inbox-note");
          noteEl.onblur = () => {
            google.script.run.bvInboxUpdateNote(it.id, noteEl.value);
            it.note = noteEl.value;
          };
          if (it.done) {
            card.querySelector('[data-act="restore"]').onclick = () => {
              google.script.run.withSuccessHandler(() => {
                it.done = false;
                updateInboxBadge(bvInboxItems);
                bvRefreshMediaCounts();
                syncTabLabelsAndThumb();
                drawGrid();
                if (typeof showToast === "function") showToast("Moved back to Pending");
              }).bvInboxToggleDone(it.id, false);
            };
            card.querySelector('[data-act="del"]').onclick = () => {
              window.bvConfirmModal(
                "Move Screenshot to Trash",
                "Move this screenshot to BonusVault Trash? You can undo or recover it later.",
                () => {
                  const removed = it;
                  google.script.run.withSuccessHandler(() => {
                    bvInboxItems = bvInboxItems.filter((x) => x.id !== removed.id);
                    updateInboxBadge(bvInboxItems);
                    bvRefreshMediaCounts();
                    syncTabLabelsAndThumb();
                    drawGrid();
                    bvRefreshStorageButton();
                    if (typeof showUndoToast === "function") {
                      showUndoToast("Moved to Trash", () => {
                        google.script.run.withSuccessHandler((res) => {
                          if (res && res.ok) {
                            if (bvInboxOpen) openInboxPage();
                            else refreshInboxBadge();
                          }
                        }).bvInboxRestore(removed.id);
                      });
                    } else if (typeof showToast === "function") {
                      showToast("Moved to Trash");
                    }
                  }).bvInboxDelete(removed.id);
                },
                null,
                { okLabel: "Move to Trash", danger: true }
              );
            };
          } else {
            card.querySelector('[data-act="acc"]').onclick = () => typeof newAccount === "function" && newAccount();
            card.querySelector('[data-act="txn"]').onclick = () => {
              bvInboxOpen = false;
              navigate("transactions", { allowAdvanced: true });
              if (typeof newTransaction === "function") newTransaction();
            };
            card.querySelector('[data-act="inc"]').onclick = () => {
              bvInboxOpen = false;
              navigate("taxes");
              setTimeout(() => typeof bvIncomeEdit === "function" && bvIncomeEdit(), 150);
            };
            card.querySelector('[data-act="done"]').onclick = () => {
              google.script.run.withSuccessHandler(() => {
                it.done = true;
                updateInboxBadge(bvInboxItems);
                bvRefreshMediaCounts();
                syncTabLabelsAndThumb();
                drawGrid();
                showUndoToast("Screenshot marked completed", () => {
                  google.script.run.withSuccessHandler(() => {
                    it.done = false;
                    updateInboxBadge(bvInboxItems);
                    bvRefreshMediaCounts();
                    if (bvInboxOpen) {
                      syncTabLabelsAndThumb();
                      drawGrid();
                    }
                  }).bvInboxToggleDone(it.id, false);
                });
              }).bvInboxToggleDone(it.id, true);
            };
          }
        }
        grid.appendChild(card);
      });
    };

    document.querySelectorAll("#bv-inbox-tabs button").forEach((b) => {
      b.onclick = () => {
        bvInboxFilter = b.dataset.f;
        syncTabLabelsAndThumb();
        drawGrid();
      };
    });
    document.getElementById("bv-inbox-search").addEventListener("input", (e) => {
      bvInboxSearch = e.target.value;
      drawGrid();
    });
    document.getElementById("bv-inbox-acc-sel").addEventListener("change", (e) => {
      bvInboxAccountFilter = e.target.value;
      drawGrid();
    });

    if (typeof bvSyncSegThumbs === "function") bvSyncSegThumbs();
    bvRefreshStorageButton();

    google.script.run.withSuccessHandler((items) => {
      bvInboxItems = items || [];
      updateInboxBadge(bvInboxItems);
      bvRefreshMediaCounts();
      syncTabLabelsAndThumb();
      drawGrid();
      bvRefreshStorageButton();
    }).bvInboxList();
  }

  // --- Account Editor "5. Screenshots" Section ---
  function renderAccountEditorScreenshots() {
    const body = document.getElementById("bv-acc-shots-body");
    if (!body) return;
    const accId = typeof currentEditId !== "undefined" ? currentEditId : null;
    if (!accId) {
      if (window.__bvOfflineApp || window.__bvScriptable) {
        const summary = document.getElementById("bv-acc-shots-summary");
        if (summary) summary.textContent = "No screenshots attached yet";
      }
      body.innerHTML = `<p class="bv-acc-help" style="margin:0;">Save this account first, then attach or upload screenshots here.</p>`;
      return;
    }
    body.innerHTML = `
      <div class="bv-acc-shot-upload">
        <span style="font-size:13px;color:var(--muted);">Upload screenshots directly to this account (sorted by original EXIF date).</span>
        <button type="button" class="btn btn-primary" id="bv-acc-shot-add-btn">+ Upload Screenshot</button>
        <input type="file" id="bv-acc-shot-file" accept="image/*" multiple style="display:none;" />
      </div>
      <div id="bv-acc-shot-list"></div>
    `;
    const fileInput = document.getElementById("bv-acc-shot-file");
    document.getElementById("bv-acc-shot-add-btn").onclick = () => fileInput.click();
    fileInput.onchange = () => {
      Array.from(fileInput.files || []).forEach((f) => saveInboxFile(f, { accountIds: [accId], onDone: () => renderAccountEditorScreenshots() }));
      fileInput.value = "";
    };
    google.script.run.withSuccessHandler((items) => {
      bvInboxItems = items || [];
      updateInboxBadge(bvInboxItems);
      const list = document.getElementById("bv-acc-shot-list");
      if (!list) return;
      const mine = bvInboxItems.filter((it) => Array.isArray(it.accountIds) && it.accountIds.includes(accId));
      const summary = document.getElementById("bv-acc-shots-summary");
      if (summary) summary.textContent = mine.length ? `${mine.length} screenshot${mine.length === 1 ? "" : "s"} attached` : "No screenshots attached yet";
      if (!mine.length) {
        list.innerHTML = `<p style="color:var(--muted);font-size:13px;margin:6px 0;">No screenshots assigned to this account yet. Assign them from Inbox / Media or upload above.</p>`;
        return;
      }
      const grid = document.createElement("div");
      grid.className = "bv-acc-shot-grid";
      mine.forEach((it) => {
        const isRO = !!it.readOnlyArchive;
        const card = document.createElement("div");
        card.className = "bv-media-card" + (isRO ? " is-readonly" : "");
        card.innerHTML = `
          <div class="bv-inbox-thumb-wrap"><img ${it.thumbKey ? `data-bv-thumb="${esc(it.thumbKey)}" ` : ""}src="${it.dataUrl}" alt="Account screenshot" /></div>
          <div class="bv-media-card-body">
            <div class="bv-shot-date-slot"></div>
            <textarea class="bv-inbox-note" rows="2" ${isRO ? "readonly" : ""} placeholder="${isRO ? "No note" : "Note…"}">${esc(it.note || "")}</textarea>
            <div class="bv-shot-chips-slot"></div>
          </div>
        `;
        card.querySelector(".bv-inbox-thumb-wrap").onclick = () => openInboxLightbox(it);
        if (isRO) {
          card.querySelector(".bv-shot-date-slot").innerHTML = `<div class="bv-shot-date-row"><span class="bv-shot-ro-date">${esc(bvFormatShotDate(it.capturedAt || it.createdAt))}</span></div>`;
          if (it.thumbName && typeof window.__bvRequestThumb === "function") {
            window.__bvRequestThumb(it.profileId || "default", it.thumbName);
          }
        } else {
          card.querySelector(".bv-shot-date-slot").appendChild(bvRenderDateRow(it, () => renderAccountEditorScreenshots()));
          card.querySelector(".bv-shot-chips-slot").appendChild(bvRenderAccountChipPicker(it, () => renderAccountEditorScreenshots()));
          const noteEl = card.querySelector(".bv-inbox-note");
          noteEl.onblur = () => {
            google.script.run.bvInboxUpdateNote(it.id, noteEl.value);
            it.note = noteEl.value;
          };
        }
        grid.appendChild(card);
      });
      list.innerHTML = "";
      list.appendChild(grid);
    }).bvInboxList();
  }

  function injectAccountScreenshotsSection() {
    const modal = document.getElementById("acc-modal");
    const sidebar = modal && modal.querySelector(".bv-acc-sidebar");
    const scroll = modal && modal.querySelector("#bv-acc-scroll");
    if (!sidebar || !scroll) return;
    if (!sidebar.querySelector('[data-bv-acc-nav="screenshots"]')) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "bv-acc-nav-button";
      btn.dataset.bvAccNav = "screenshots";
      btn.innerHTML = `<span>05</span> Screenshots`;
      btn.onclick = () => typeof window.bvAccOpenSection === "function" && window.bvAccOpenSection("screenshots");
      const note = sidebar.querySelector(".bv-acc-sidebar-note");
      if (note) sidebar.insertBefore(btn, note);
      else sidebar.appendChild(btn);
    }
    if (!scroll.querySelector('[data-bv-acc-section="screenshots"]')) {
      const sec = document.createElement("section");
      sec.className = "bv-acc-section";
      sec.dataset.bvAccSection = "screenshots";
      sec.dataset.open = "false";
      sec.innerHTML = `
        <button type="button" class="bv-acc-section-head" aria-expanded="false" onclick="bvAccOpenSection('screenshots')">
          <span><span class="bv-acc-section-name">5. Screenshots</span><span class="bv-acc-section-summary" id="bv-acc-shots-summary">Attached screenshots & media</span></span><span class="bv-acc-section-chevron">⌄</span>
        </button>
        <div class="bv-acc-section-body" id="bv-acc-shots-body"></div>
      `;
      scroll.appendChild(sec);
    }
  }

  // --- Account Editor "6. Planned Transfers" Section (never touches Fee Tracker) ---
  function bvFindAccountForTransferId(mtId) {
    if (!mtId || typeof monthlyTransfers === "undefined" || !Array.isArray(monthlyTransfers)) return null;
    if (typeof accounts === "undefined" || !Array.isArray(accounts)) return null;
    const mt = monthlyTransfers.find((t) => t.id === mtId);
    if (!mt) return null;
    if (mt.to) {
      const byTo = accounts.find((a) => a.id === mt.to);
      if (byTo) return byTo;
    }
    if (mt.from) {
      const byFrom = accounts.find((a) => a.id === mt.from || String(a.accountName || a.name || "").trim().toLowerCase() === String(mt.from).trim().toLowerCase());
      if (byFrom) return byFrom;
    }
    return null;
  }

  function bvTransfersForAccount(accId) {
    if (!accId || typeof monthlyTransfers === "undefined" || !Array.isArray(monthlyTransfers)) return [];
    const acc = (typeof accounts !== "undefined" && Array.isArray(accounts)) ? accounts.find((a) => a.id === accId) : null;
    const accName = acc ? String(acc.accountName || acc.name || "").trim().toLowerCase() : "";
    return monthlyTransfers.filter((mt) => {
      if (!mt) return false;
      if (mt.to === accId || mt.from === accId) return true;
      if (accName && mt.from && String(mt.from).trim().toLowerCase() === accName) return true;
      return false;
    });
  }

  function renderAccountEditorTransfers() {
    const body = document.getElementById("bv-acc-transfers-body");
    const summary = document.getElementById("bv-acc-transfers-summary");
    if (!body) return;
    const accId = typeof currentEditId !== "undefined" ? currentEditId : null;
    if (!accId) {
      if (summary) summary.textContent = "No planned transfers linked";
      body.innerHTML = `<p class="bv-acc-help" style="margin:0;">Save this account first, then add one-time or recurring planned transfers here (separate from Fee Tracker).</p>`;
      return;
    }
    const mine = bvTransfersForAccount(accId);
    if (summary) {
      summary.textContent = mine.length
        ? `${mine.length} planned transfer${mine.length === 1 ? "" : "s"} linked`
        : "No planned transfers linked";
    }
    const headHtml = `
      <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;margin-bottom:12px;">
        <span style="font-size:12.5px;color:var(--muted);">One-time or recurring transfers linked to this account. These stay separate from Fee Tracker.</span>
        <button type="button" class="btn btn-primary" id="bv-acc-add-transfer-btn" style="padding:7px 14px;font-size:12.5px;">+ New Transfer</button>
      </div>
    `;
    if (!mine.length) {
      body.innerHTML = headHtml + `<p style="color:var(--muted);font-size:13px;margin:6px 0;">No planned transfers linked to this account yet.</p>`;
    } else {
      const rowsHtml = mine.map((mt) => {
        const isDone = !!(mt.satisfied || mt.manuallySatisfied);
        const deadline = typeof getNextDeadline === "function" ? getNextDeadline(mt) : (mt.exactDate || "—");
        const freq = mt.frequency || "monthly";
        return `
          <div class="bv-acc-transfer-row" data-mt-id="${esc(mt.id)}" style="display:flex;align-items:center;justify-content:space-between;gap:12px;padding:12px;margin-bottom:8px;border-radius:12px;border:1px solid var(--bv-border,#2b2b2b);background:var(--bv-raised,#1a1a1a);cursor:pointer;">
            <div style="min-width:0;flex:1;">
              <div style="font-weight:700;font-size:14px;color:var(--text,#f2f2f2);">${esc(mt.description || mt.category || "Planned Transfer")}</div>
              <div style="font-size:12.5px;color:var(--muted,#9a9a9a);margin-top:2px;">${esc(mt.from || "—")} → ${esc(mt.toName || mt.to || "—")} · ${esc(freq)} · Next: ${esc(deadline)}</div>
              <div style="font-size:11.5px;margin-top:3px;color:${isDone ? "#22c55e" : "var(--muted,#888)"};">${isDone ? "✓ Satisfied" : "Pending"} · ${esc(mt.category || "Other")}</div>
            </div>
            <div style="text-align:right;flex-shrink:0;">
              <div style="font-weight:800;font-size:15px;color:var(--accent,#00ff9d);">$${esc(mt.amount || 0)}</div>
              <button type="button" class="btn bv-acc-mt-details-btn" data-mt-id="${esc(mt.id)}" style="margin-top:6px;padding:4px 10px;font-size:11.5px;">Details</button>
            </div>
          </div>
        `;
      }).join("");
      body.innerHTML = headHtml + `<div>${rowsHtml}</div>`;
    }
    const addBtn = body.querySelector("#bv-acc-add-transfer-btn");
    if (addBtn) {
      addBtn.onclick = () => {
        if (typeof newMonthlyTransfer === "function") newMonthlyTransfer({ toAccountId: accId });
      };
    }
    body.querySelectorAll(".bv-acc-transfer-row").forEach((row) => {
      row.onclick = (e) => {
        if (e.target.closest(".bv-acc-mt-details-btn")) return;
        if (typeof editMonthlyTransfer === "function") editMonthlyTransfer(row.dataset.mtId);
      };
    });
    body.querySelectorAll(".bv-acc-mt-details-btn").forEach((b) => {
      b.onclick = (e) => {
        e.stopPropagation();
        window.bvOpenTransferDetailsModal(b.dataset.mtId);
      };
    });
  }

  function injectAccountTransfersSection() {
    const modal = document.getElementById("acc-modal");
    const sidebar = modal && modal.querySelector(".bv-acc-sidebar");
    const scroll = modal && modal.querySelector("#bv-acc-scroll");
    if (!sidebar || !scroll) return;
    if (!sidebar.querySelector('[data-bv-acc-nav="transfers"]')) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "bv-acc-nav-button";
      btn.dataset.bvAccNav = "transfers";
      btn.innerHTML = `<span>06</span> Planned Transfers`;
      btn.onclick = () => typeof window.bvAccOpenSection === "function" && window.bvAccOpenSection("transfers");
      const note = sidebar.querySelector(".bv-acc-sidebar-note");
      if (note) sidebar.insertBefore(btn, note);
      else sidebar.appendChild(btn);
    }
    if (!scroll.querySelector('[data-bv-acc-section="transfers"]')) {
      const sec = document.createElement("section");
      sec.className = "bv-acc-section";
      sec.dataset.bvAccSection = "transfers";
      sec.dataset.open = "false";
      sec.innerHTML = `
        <button type="button" class="bv-acc-section-head" aria-expanded="false" onclick="bvAccOpenSection('transfers')">
          <span><span class="bv-acc-section-name">6. Planned Transfers</span><span class="bv-acc-section-summary" id="bv-acc-transfers-summary">No planned transfers linked</span></span><span class="bv-acc-section-chevron">⌄</span>
        </button>
        <div class="bv-acc-section-body" id="bv-acc-transfers-body"></div>
      `;
      scroll.appendChild(sec);
    }
  }

  window.bvOnTransferSaved = function () {
    if (typeof loadData === "function") {
      loadData(() => {
        const accModal = document.getElementById("acc-modal");
        if (accModal && accModal.style.display === "flex") renderAccountEditorTransfers();
      });
    }
  };

  window.bvOpenTransferDetailsModal = function (id) {
    const mt = (typeof monthlyTransfers !== "undefined" && Array.isArray(monthlyTransfers))
      ? monthlyTransfers.find((t) => t.id === id)
      : null;
    if (!mt) return;
    const existing = document.getElementById("bv-transfer-details-modal");
    if (existing) existing.remove();
    const isManual = !!(mt.manuallySatisfied && mt.satisfied);
    const statusText = isManual
      ? `Manually satisfied (${mt.satisfiedDate || "N/A"})`
      : (mt.satisfied ? `Automatically satisfied (${mt.satisfiedDate || "N/A"})` : "Pending");
    const freq = mt.frequency || "monthly";
    const schedule = freq === "once"
      ? (mt.exactDate || "No date set")
      : (freq === "custom" ? ((mt.customDates || []).join(", ") || "No dates set") : (mt.range || "Not specified"));
    const nextDeadline = typeof getNextDeadline === "function" ? getNextDeadline(mt) : "—";

    const wrap = document.createElement("div");
    wrap.id = "bv-transfer-details-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.style.zIndex = "12500";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" style="width:min(520px,92vw);">
        <div class="bv-note-modal-head">
          <h3>${esc(mt.description || "Planned Transfer Details")}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body" style="display:flex;flex-direction:column;gap:12px;font-size:13.5px;">
          <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Description</span><div style="margin-top:3px;color:var(--text);white-space:pre-wrap;">${esc(mt.description || "No description provided")}</div></div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;">
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Amount</span><div style="margin-top:3px;font-weight:800;font-size:16px;color:var(--accent);">$${esc(mt.amount || 0)}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Category</span><div style="margin-top:3px;">${esc(mt.category || "Other")}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">From</span><div style="margin-top:3px;">${esc(mt.from || "—")}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">To</span><div style="margin-top:3px;">${esc(mt.toName || mt.to || "—")}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Frequency</span><div style="margin-top:3px;text-transform:capitalize;">${esc(freq)}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Schedule</span><div style="margin-top:3px;">${esc(schedule)}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Next Deadline</span><div style="margin-top:3px;">${esc(nextDeadline)}</div></div>
            <div><span style="color:var(--muted);font-size:11.5px;text-transform:uppercase;letter-spacing:.05em;">Status</span><div style="margin-top:3px;">${esc(statusText)}</div></div>
          </div>
        </div>
        <div class="bv-note-modal-foot" style="justify-content:space-between;gap:8px;flex-wrap:wrap;">
          <button type="button" class="btn" id="bv-td-delete" style="color:#ff6b6b;border-color:#5a2323;">Delete</button>
          <div style="display:flex;gap:8px;flex-wrap:wrap;">
            ${bvFindAccountForTransferId(mt.id) ? `<button type="button" class="btn" id="bv-td-edit-acc">Edit Account</button>` : ""}
            <button type="button" class="btn" id="bv-td-dup">Duplicate</button>
            <button type="button" class="btn btn-primary" id="bv-td-edit">Edit</button>
          </div>
        </div>
      </div>
    `;
    const close = () => wrap.remove();
    wrap.onclick = (e) => { if (e.target === wrap) close(); };
    wrap.querySelector(".bv-acc-close").onclick = close;
    const editAccBtn = wrap.querySelector("#bv-td-edit-acc");
    if (editAccBtn) {
      editAccBtn.onclick = () => {
        const linked = bvFindAccountForTransferId(mt.id);
        close();
        if (linked && typeof editAccount === "function") editAccount(linked.id);
      };
    }
    wrap.querySelector("#bv-td-edit").onclick = () => {
      close();
      if (typeof editMonthlyTransfer === "function") editMonthlyTransfer(mt.id);
    };
    wrap.querySelector("#bv-td-dup").onclick = () => {
      close();
      if (typeof window.bvDuplicateTransfer === "function") window.bvDuplicateTransfer(mt.id);
    };
    wrap.querySelector("#bv-td-delete").onclick = () => {
      close();
      window.bvConfirmModal(
        "Delete Planned Transfer?",
        `Delete "${mt.description || mt.category || "this transfer"}"?`,
        () => {
          google.script.run.withSuccessHandler(() => {
            if (typeof showToast === "function") showToast("Transfer deleted");
            window.bvOnTransferSaved();
            if (typeof activePage === "function" && activePage() === "transfers" && typeof loadData === "function") {
              loadData(() => renderPage("transfers"));
            }
          }).deleteMonthlyTransfer(mt.id);
        },
        null,
        { okLabel: "Delete", danger: true }
      );
    };
    document.body.appendChild(wrap);
  };

  // Global ⌘V paste support anywhere inside Media & Inbox (or when pasting an image outside inputs)
  document.addEventListener("paste", (e) => {
    const tag = (e.target && e.target.tagName || "").toLowerCase();
    if (!bvInboxOpen && (tag === "input" || tag === "textarea")) return;
    const files = Array.from((e.clipboardData && e.clipboardData.items) || [])
      .filter((i) => i.type && i.type.startsWith("image/"))
      .map((i) => i.getAsFile())
      .filter(Boolean);
    if (files.length) {
      e.preventDefault();
      const targetIds = bvInboxOpen && bvInboxAccountFilter !== "all" && bvInboxAccountFilter !== "unassigned" ? [bvInboxAccountFilter] : [];
      files.forEach((f) => saveInboxFile(f, { accountIds: targetIds }));
    }
  });

  // Reset bvInboxOpen whenever normal navigation runs
  document.addEventListener("click", (e) => {
    const navItem = e.target.closest(".sidebar .nav-item");
    if (navItem) {
      if (navItem.id !== "bv-nav-inbox") bvInboxOpen = false;
    }
  });

  // ============================================================================
  // 10. Synced Account & Portal Card Scale System (Dashboard + Accounts)
  // ============================================================================
  function applyCardScale(scale) {
    const val = Math.max(0.6, Math.min(1.25, Number(scale) || 1));
    bvCardScale = val;
    document.documentElement.style.setProperty("--bv-card-scale", String(val));
    const out = document.getElementById("bv-scale-output");
    if (out) out.textContent = `${Math.round(val * 100)}%`;
    const slider = document.getElementById("bv-scale-slider");
    if (slider && Number(slider.value) !== Math.round(val * 100)) slider.value = String(Math.round(val * 100));
    document.querySelectorAll(".bv-scale-preset-btn").forEach((b) => {
      b.classList.toggle("active", Math.abs(Number(b.dataset.scale) - val) < 0.03);
    });
  }

  function loadCardScale() {
    if (bvCardScaleLoaded) return;
    if (!window.google || !google.script || !google.script.run) return;
    bvCardScaleLoaded = true;
    google.script.run.withSuccessHandler((theme) => {
      if (theme && theme.cardScale !== undefined) {
        applyCardScale(theme.cardScale);
      } else {
        applyCardScale(1);
      }
    }).getThemeSettings();
  }

  function persistCardScale(scale) {
    const val = Math.max(0.6, Math.min(1.25, Number(scale) || 1));
    applyCardScale(val);
    if (!window.google || !google.script || !google.script.run) return;
    google.script.run.withSuccessHandler((theme) => {
      const updated = Object.assign({}, theme || {}, { cardScale: val });
      if (typeof currentTheme !== "undefined" && currentTheme) currentTheme.cardScale = val;
      google.script.run.withSuccessHandler(() => {
        if (typeof showToast === "function") showToast(`Card size set to ${Math.round(val * 100)}%`);
      }).saveThemeSettings(updated);
    }).getThemeSettings();
  }

  function injectCardScaleSettings() {
    if (activePage() !== "settings") return;
    const appearanceCard = document.querySelector(".bv-settings-appearance .bv-settings-card-body");
    if (!appearanceCard || document.getElementById("bv-scale-panel")) return;

    const pct = Math.round(bvCardScale * 100);
    const panel = document.createElement("div");
    panel.id = "bv-scale-panel";
    panel.className = "bv-scale-panel";
    panel.innerHTML = `
      <div class="bv-scale-head">
        <strong>Account & Portal Card Size</strong>
        <span class="bv-scale-output" id="bv-scale-output">${pct}%</span>
      </div>
      <p style="font-size:12.5px;color:var(--muted);margin:0 0 10px;line-height:1.45;">
        Scales account and portal offer cards identically on both <strong>Dashboard</strong> and <strong>Accounts</strong> so you can see more at once with less scrolling.
      </p>
      <input type="range" id="bv-scale-slider" class="bv-scale-slider" min="60" max="125" step="5" value="${pct}" />
      <div class="bv-scale-presets">
        <button type="button" class="bv-scale-preset-btn" data-scale="0.65">Compact (65%)</button>
        <button type="button" class="bv-scale-preset-btn" data-scale="0.80">Balanced (80%)</button>
        <button type="button" class="bv-scale-preset-btn" data-scale="1.00">Default (100%)</button>
        <button type="button" class="bv-scale-preset-btn" data-scale="1.20">Large (120%)</button>
      </div>
    `;

    const slider = panel.querySelector("#bv-scale-slider");
    slider.addEventListener("input", () => applyCardScale(Number(slider.value) / 100));
    slider.addEventListener("change", () => persistCardScale(Number(slider.value) / 100));
    panel.querySelectorAll(".bv-scale-preset-btn").forEach((btn) => {
      btn.onclick = () => persistCardScale(Number(btn.dataset.scale));
    });

    appearanceCard.appendChild(panel);
    applyCardScale(bvCardScale);
    injectHoverEffectsSettings(appearanceCard);
    injectStorageFoldersSettings();
    injectSyncSettings();
    injectCalendarSettings();
    injectNotifierSettings();
    injectUpdatesSettings();
    injectProfilesSettings();
  }

  function injectStorageFoldersSettings() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (activePage() !== "settings") return;
    if (document.getElementById("bv-settings-storage-card")) return;
    const shell = document.querySelector(".bv-settings-shell");
    if (!shell) return;
    const card = document.createElement("div");
    card.id = "bv-settings-storage-card";
    card.className = "bv-settings-card bv-settings-storage";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">🗂</div>
        <div>
          <h3>Storage Folders</h3>
          <p class="bv-muted">Open your local data, screenshot previews, or cloud sync folder.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <p id="bv-settings-storage-meta" class="bv-settings-hint" style="margin:0 0 12px;">Checking screenshot preview storage…</p>
        <div class="bv-settings-inline" style="flex-wrap:wrap;gap:8px;">
          <button type="button" class="btn btn-primary" id="bv-open-local-previews">Open Previews</button>
          <button type="button" class="btn" id="bv-open-icloud-root">Open Sync Folder</button>
          <button type="button" class="btn" id="bv-open-data-dir">Open Data Folder</button>
          <button type="button" class="btn" id="bv-open-scriptable-thumbs" style="display:none;">Open iPhone Mirror</button>
          <button type="button" class="btn" id="bv-open-icloud-trash" style="display:none;">Open Trash</button>
        </div>
      </div>
    `;
    const firstCard = shell.querySelector(".bv-settings-card");
    if (firstCard && firstCard.nextSibling) shell.insertBefore(card, firstCard.nextSibling);
    else shell.appendChild(card);

    card.querySelector("#bv-open-local-previews").onclick = () => bvOpenFolder("local_previews");
    card.querySelector("#bv-open-icloud-root").onclick = () => bvOpenFolder("sync_root");
    card.querySelector("#bv-open-data-dir").onclick = () => bvOpenFolder("data_dir");
    card.querySelector("#bv-open-scriptable-thumbs").onclick = () => bvOpenFolder("scriptable_thumbs");
    card.querySelector("#bv-open-icloud-trash").onclick = () => bvOpenFolder("icloud_trash");
    bvRefreshStorageButton();
  }

  function injectSyncSettings() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (activePage() !== "settings") return;
    if (document.getElementById("bv-sync-card")) return;
    const shell = document.querySelector(".bv-settings-shell");
    if (!shell) return;
    const card = document.createElement("div");
    card.id = "bv-sync-card";
    card.className = "bv-settings-card";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">☁️</div>
        <div>
          <h3>Cloud Sync Folder</h3>
          <p class="bv-muted">Automatically syncs all profiles and your active selection using per-record Last-Write-Wins merging — zero API keys or logins required.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <div class="bv-settings-url-row" style="margin-bottom:10px;">
          <input id="bv-sync-folder-input" type="text" placeholder="Auto-detect iCloud Drive, or pick Dropbox / OneDrive / Google Drive / Syncthing…" />
          <button type="button" class="btn" id="bv-sync-browse-btn">Browse…</button>
          <button type="button" class="btn btn-primary" id="bv-sync-save-btn">Save</button>
        </div>
        <div class="bv-settings-inline" style="flex-wrap:wrap;gap:8px;margin-top:0;">
          <button type="button" class="btn" id="bv-sync-icloud-btn" style="display:none;">Use iCloud Drive</button>
          <button type="button" class="btn" id="bv-sync-local-btn">Local-Only</button>
          <button type="button" class="btn" id="bv-sync-now-btn">↻ Sync Now</button>
        </div>
        <p id="bv-sync-status" class="bv-settings-hint" role="status">Loading sync settings…</p>
      </div>
    `;
    const anchor = document.getElementById("bv-settings-storage-card") || shell.firstChild;
    if (anchor && anchor.nextSibling) shell.insertBefore(card, anchor.nextSibling);
    else shell.appendChild(card);

    const input = card.querySelector("#bv-sync-folder-input");
    const status = card.querySelector("#bv-sync-status");
    const icloudBtn = card.querySelector("#bv-sync-icloud-btn");

    const refresh = () => {
      google.script.run.withSuccessHandler((s) => {
        if (!s) return;
        input.value = s.activeFolder || "";
        if (s.icloudDetected && !s.isUsingIcloud) {
          icloudBtn.style.display = "";
          icloudBtn.title = s.icloudDetected;
        } else {
          icloudBtn.style.display = "none";
        }
        status.textContent = s.isLocalOnly
          ? "Local-only mode — data stays on this device. Choose iCloud, Dropbox, OneDrive, Google Drive, Nextcloud, or Syncthing to sync across devices."
          : `Syncing all profiles to: ${s.activeFolder} (${s.mode === "icloud" ? "iCloud Drive" : "custom folder"})`;
      }).bvGetSyncSettings();
    };
    refresh();

    card.querySelector("#bv-sync-browse-btn").onclick = () => {
      google.script.run.withSuccessHandler((res) => {
        if (res && res.ok && res.path) {
          input.value = res.path;
          if (res.wasAutoNested) {
            status.textContent = `Using subfolder "${res.path}" so ${res.isIcloud ? "iCloud Drive" : "that folder"} stays tidy — click Save to apply.`;
          } else if (res.isIcloud) {
            status.textContent = `Selected iCloud Drive folder: ${res.path} — click Save to apply.`;
          }
          // Re-check iCloud detection in case macOS just granted permission.
          google.script.run.withSuccessHandler((s) => {
            if (!s) return;
            if (s.icloudDetected && !s.isUsingIcloud && !res.isIcloud) {
              icloudBtn.style.display = "";
              icloudBtn.title = s.icloudDetected;
            } else {
              icloudBtn.style.display = "none";
            }
          }).bvGetSyncSettings();
        }
      }).bvPickFolder("Choose BonusVault Sync Folder");
    };
    card.querySelector("#bv-sync-save-btn").onclick = () => {
      const val = input.value.trim();
      const mode = val ? "custom" : "local";
      status.textContent = "Saving and merging profiles…";
      google.script.run.withSuccessHandler((res) => {
        refresh();
        if (typeof showToast === "function") showToast(`Sync updated (${res.edits || 0} merge(s), ${res.shots || 0} shot(s))`);
        bvRefreshProfiles();
      }).withFailureHandler((e) => {
        status.textContent = "Error: " + (e.message || e);
      }).bvSetSyncFolder(val, mode);
    };
    icloudBtn.onclick = () => {
      status.textContent = "Connecting to iCloud Drive…";
      google.script.run.withSuccessHandler(() => {
        refresh();
        if (typeof showToast === "function") showToast("Switched sync to iCloud Drive");
        bvRefreshProfiles();
      }).bvSetSyncFolder("", "icloud");
    };
    card.querySelector("#bv-sync-local-btn").onclick = () => {
      google.script.run.withSuccessHandler(() => {
        refresh();
        if (typeof showToast === "function") showToast("Switched to local-only mode");
      }).bvSetSyncFolder("", "local");
    };
    card.querySelector("#bv-sync-now-btn").onclick = () => {
      status.textContent = "Syncing…";
      google.script.run.withSuccessHandler((res) => {
        status.textContent = (res && res.message) || "Synced.";
        if (typeof showToast === "function") showToast((res && res.message) || "Synced");
        bvRefreshProfiles();
      }).bvSyncAllNow();
    };
  }

  function injectNotifierSettings() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (activePage() !== "settings") return;
    if (document.getElementById("bv-notifier-card")) return;
    const calCard = document.getElementById("bv-calendar-card");
    const shell = document.querySelector(".bv-settings-shell");
    if (!shell) return;
    const card = document.createElement("div");
    card.id = "bv-notifier-card";
    card.className = "bv-settings-card";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">🔔</div>
        <div>
          <h3>Reminders & System Tray</h3>
          <p class="bv-muted">Native deadline alerts across macOS, Windows, and Linux — plus optional ntfy.sh phone push.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <div style="display:flex;flex-direction:column;gap:12px;">
          <label class="bv-settings-check">
            <input type="checkbox" id="bv-notif-tray" /><span>Keep running in system tray when closing the window</span>
          </label>
          <label class="bv-settings-check">
            <input type="checkbox" id="bv-notif-enabled" /><span>Send native OS notifications for upcoming & overdue deadlines</span>
          </label>
          <div style="display:flex;gap:16px;flex-wrap:wrap;align-items:flex-end;margin-top:4px;">
            <label style="display:flex;flex-direction:column;gap:6px;margin:0;font-size:13px;color:var(--muted);">
              <span style="white-space:nowrap;">Notify days ahead</span>
              <input type="number" id="bv-notif-days" min="0" max="60" style="width:84px;padding:8px 10px;border-radius:8px;margin:0;" />
            </label>
            <label style="display:flex;flex-direction:column;gap:6px;margin:0;font-size:13px;color:var(--muted);flex:1;min-width:220px;">
              <span style="white-space:nowrap;">Optional ntfy.sh topic</span>
              <input type="text" id="bv-notif-ntfy" placeholder="e.g. my-secret-bonusvault-topic" style="width:100%;margin:0;" />
            </label>
          </div>
          <div class="bv-settings-inline" style="margin-top:4px;gap:8px;">
            <button type="button" class="btn btn-primary" id="bv-notif-save">Save Preferences</button>
            <button type="button" class="btn" id="bv-notif-test">Send Test Notification</button>
          </div>
          <p id="bv-notif-status" class="bv-settings-hint" style="margin:0;"></p>
        </div>
      </div>
    `;
    if (calCard) calCard.insertAdjacentElement("afterend", card);
    else shell.appendChild(card);

    const trayEl = card.querySelector("#bv-notif-tray");
    const enEl = card.querySelector("#bv-notif-enabled");
    const daysEl = card.querySelector("#bv-notif-days");
    const ntfyEl = card.querySelector("#bv-notif-ntfy");
    const status = card.querySelector("#bv-notif-status");

    google.script.run.withSuccessHandler((s) => {
      if (!s) return;
      trayEl.checked = !!s.trayEnabled;
      enEl.checked = !!s.notificationsEnabled;
      daysEl.value = String(s.notifyDaysAhead ?? 3);
      ntfyEl.value = s.ntfyTopic || "";
    }).bvGetNotifierSettings();

    card.querySelector("#bv-notif-save").onclick = () => {
      google.script.run.withSuccessHandler(() => {
        status.textContent = "Notification preferences saved.";
        if (typeof showToast === "function") showToast("Saved reminder settings");
      }).bvSaveNotifierSettings({
        trayEnabled: trayEl.checked,
        notificationsEnabled: enEl.checked,
        notifyDaysAhead: Number(daysEl.value) || 3,
        ntfyTopic: ntfyEl.value.trim(),
      });
    };
    card.querySelector("#bv-notif-test").onclick = () => {
      google.script.run.withSuccessHandler((res) => {
        status.textContent = (res && res.message) || "Test notification sent.";
      }).bvTestNotification();
    };
  }

  let bvProfilesCache = null;

  function bvHasActiveEdit() {
    const el = document.activeElement;
    const typing = el && /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) && el.type !== "button" && el.id !== "bv-profile-select";
    const modalOpen = !!document.querySelector('.modal[style*="flex"], #bv-iv-modal, #bv-note-modal');
    return !!(typing || modalOpen);
  }

  function bvHardReload() {
    if (window.__bvOfflineApp && typeof window.__bvReloadActiveProfile === "function") {
      window.__bvReloadActiveProfile();
      return;
    }
    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.bvReload) {
      window.webkit.messageHandlers.bvReload.postMessage("reload");
    } else {
      location.reload();
    }
  }

  function bvSwitchProfileSafe(pid, name, skipDirtyCheck) {
    if (!pid) return;
    const doSwitch = () => {
      google.script.run.withSuccessHandler(() => {
        if (typeof showToast === "function") showToast("Switched to profile: " + (name || pid));
        setTimeout(bvHardReload, 100);
      }).withFailureHandler((err) => {
        if (typeof showToast === "function") showToast("Could not switch profile: " + (err.message || err));
      }).bvProfileSwitch(pid);
    };
    if (!skipDirtyCheck && bvHasActiveEdit()) {
      window.bvConfirmModal(
        "Switch Profile?",
        "You have an open form or active edit. Switch to \"" + (name || pid) + "\" anyway?",
        doSwitch,
        () => {
          const sel = document.getElementById("bv-profile-select");
          if (sel && bvProfilesCache) sel.value = bvProfilesCache.activeProfile;
          const msel = document.getElementById("bv-mobile-profile-sel");
          if (msel && bvProfilesCache) msel.value = bvProfilesCache.activeProfile;
        },
        { okLabel: "Switch Profile" }
      );
      return;
    }
    doSwitch();
  }

  function bvRenderProfileSidebar(meta) {
    if (!meta || !Array.isArray(meta.profiles)) return;
    bvProfilesCache = meta;
    bvSyncMobileProfileSelect(meta);
    const sidebar = document.querySelector(".sidebar");
    if (!sidebar) return;
    let wrap = document.getElementById("bv-profile-sidebar");
    if (!wrap) {
      wrap = document.createElement("div");
      wrap.id = "bv-profile-sidebar";
      const logo = sidebar.querySelector(".logo");
      if (logo && logo.nextSibling) {
        sidebar.insertBefore(wrap, logo.nextSibling);
      } else {
        sidebar.appendChild(wrap);
      }
    }
    const opts = meta.profiles.map((p) => {
      const sel = p.id === meta.activeProfile ? "selected" : "";
      return `<option value="${esc(p.id)}" ${sel}>${esc(p.name)}</option>`;
    }).join("");
    const active = meta.profiles.find((p) => p.id === meta.activeProfile) || meta.profiles[0];
    const sig = meta.activeProfile + "|" + meta.profiles.map((p) => p.id + ":" + p.name).join(",");
    if (wrap.dataset.sig === sig) return;
    wrap.dataset.sig = sig;
    wrap.innerHTML = `
      <div style="font-size:11px;text-transform:uppercase;letter-spacing:.08em;color:var(--muted,#888);margin:0 6px 6px;">Profile</div>
      <div style="display:flex;gap:6px;align-items:center;">
        <select id="bv-profile-select" aria-label="Switch BonusVault profile" style="flex:1;margin:0;padding:8px 10px;border-radius:10px;font-size:13px;background:var(--bv-field,var(--surface,#1a1a1a));color:var(--text,#f0f0f0);border:1px solid var(--bv-border,#333);">
          ${opts}
        </select>
        <button type="button" id="bv-profile-quick-add" title="Add new profile" style="padding:8px 10px;border-radius:10px;font-size:14px;font-weight:700;cursor:pointer;background:var(--bv-raised,var(--surface,#1f1f1f));color:var(--accent,#00ff9d);border:1px solid var(--bv-border,#333);line-height:1;">+</button>
      </div>
      <div style="font-size:11px;color:var(--muted,#888);margin:6px 6px 0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="Calendar name">📅 ${esc(active ? (active.calendarName || "BonusVault") : "BonusVault")}</div>
    `;
    wrap.querySelector("#bv-profile-select").onchange = (e) => {
      const pid = e.target.value;
      const p = meta.profiles.find((x) => x.id === pid);
      if (pid === meta.activeProfile) return;
      bvSwitchProfileSafe(pid, p ? p.name : pid);
    };
    wrap.querySelector("#bv-profile-quick-add").onclick = () => {
      window.bvPromptModal("New Profile", "Profile name (e.g. Partner, Business):", "", (name) => {
        if (!name || !name.trim()) return;
        google.script.run.withSuccessHandler((res) => {
          if (res && res.profile) {
            bvRenderProfileSidebar(res);
            window.bvConfirmModal(
              "Profile Created",
              "Profile \"" + res.profile.name + "\" created!\nSwitch to it now?",
              () => bvSwitchProfileSafe(res.profile.id, res.profile.name),
              null,
              { okLabel: "Switch Now", cancelLabel: "Stay Here" }
            );
          }
        }).withFailureHandler((err) => {
          if (typeof showToast === "function") showToast("Create failed: " + (err.message || err));
        }).bvProfileCreate(name.trim());
      });
    };
  }

  function bvRefreshProfiles() {
    if (typeof google === "undefined" || !google.script || !google.script.run) return;
    google.script.run.withSuccessHandler((meta) => {
      if (meta) {
        bvRenderProfileSidebar(meta);
        const calHint = document.getElementById("bv-cal-name-hint");
        if (calHint) {
          const active = meta.profiles.find((p) => p.id === meta.activeProfile) || meta.profiles[0];
          calHint.textContent = (active && active.calendarName) || "BonusVault";
        }
        const profCard = document.getElementById("bv-profiles-card");
        if (profCard) bvFillProfilesCard(profCard, meta);
      }
    }).bvProfilesList();
  }

  function bvFillProfilesCard(card, meta) {
    const list = card.querySelector("#bv-profiles-list");
    if (!list || !meta || !Array.isArray(meta.profiles)) return;
    list.innerHTML = meta.profiles.map((p) => {
      const isActive = p.id === meta.activeProfile;
      return `
        <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:10px 12px;border-radius:12px;background:var(--bv-raised,var(--surface,#1a1a1a));border:1px solid ${isActive ? "var(--accent,#00ff9d)" : "var(--bv-border,#333)"};margin-bottom:8px;flex-wrap:wrap;">
          <div>
            <div style="font-weight:700;font-size:14px;color:var(--text,#f0f0f0);">
              ${esc(p.name)}
              ${isActive ? '<span style="margin-left:8px;font-size:11px;padding:2px 8px;border-radius:999px;background:var(--accent,#00ff9d);color:#000;font-weight:700;">Active</span>' : ""}
            </div>
            <div style="font-size:12px;color:var(--muted,#888);margin-top:2px;">Calendar: <strong>${esc(p.calendarName || "BonusVault")}</strong></div>
          </div>
          <div style="display:flex;gap:6px;">
            ${isActive ? "" : `<button type="button" class="btn btn-primary" data-bv-pswitch="${esc(p.id)}" data-bv-pname="${esc(p.name)}" style="padding:6px 12px;font-size:12px;">Switch</button>`}
            <button type="button" class="btn" data-bv-prename="${esc(p.id)}" data-bv-pname="${esc(p.name)}" style="padding:6px 10px;font-size:12px;">Rename</button>
            ${p.id === "default" ? "" : `<button type="button" class="btn" data-bv-pdel="${esc(p.id)}" data-bv-pname="${esc(p.name)}" style="padding:6px 10px;font-size:12px;color:#ff6b6b;">Delete</button>`}
          </div>
        </div>
      `;
    }).join("");

    list.querySelectorAll("[data-bv-pswitch]").forEach((btn) => {
      btn.onclick = () => bvSwitchProfileSafe(btn.dataset.bvPswitch, btn.dataset.bvPname);
    });
    list.querySelectorAll("[data-bv-prename]").forEach((btn) => {
      btn.onclick = () => {
        const curName = btn.dataset.bvPname;
        window.bvPromptModal("Rename Profile", `Rename "${curName}" to:`, curName, (next) => {
          if (!next || !next.trim() || next.trim() === curName) return;
          google.script.run.withSuccessHandler((res) => {
            bvRenderProfileSidebar(res);
            bvFillProfilesCard(card, res);
            if (typeof showToast === "function") showToast("Renamed to " + next.trim());
          }).bvProfileRename(btn.dataset.bvPrename, next.trim());
        });
      };
    });
    list.querySelectorAll("[data-bv-pdel]").forEach((btn) => {
      btn.onclick = () => {
        window.bvConfirmModal(
          "Remove Profile?",
          "Remove profile \"" + btn.dataset.bvPname + "\" from the profile list?\n(Its files stay safe on disk.)",
          () => {
            google.script.run.withSuccessHandler((res) => {
              bvRenderProfileSidebar(res);
              bvFillProfilesCard(card, res);
              if (res.activeProfile !== meta.activeProfile) bvHardReload();
            }).bvProfileDelete(btn.dataset.bvPdel);
          },
          null,
          { okLabel: "Remove", danger: true }
        );
      };
    });
  }

  function injectProfilesSettings() {
    if (activePage() !== "settings") return;
    const anchor = document.getElementById("bv-calendar-card") || document.querySelector(".bv-settings-connection");
    if (!anchor || document.getElementById("bv-profiles-card")) return;

    const card = document.createElement("div");
    card.id = "bv-profiles-card";
    card.className = "bv-settings-card";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">👥</div>
        <div>
          <h3>Profiles</h3>
          <p class="bv-muted">Keep separate accounts, transactions, screenshots, and calendars. All profiles sync automatically with your cloud folder.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <div id="bv-profiles-list" style="margin-bottom:10px;">Loading profiles…</div>
        <div class="bv-settings-inline" style="margin-top:0;">
          <button type="button" class="btn btn-primary" id="bv-profile-add-btn">+ New Profile</button>
        </div>
      </div>
    `;
    card.querySelector("#bv-profile-add-btn").onclick = () => {
      window.bvPromptModal("New Profile", "Profile name (e.g. Partner, Business):", "", (name) => {
        if (!name || !name.trim()) return;
        google.script.run.withSuccessHandler((res) => {
          bvRenderProfileSidebar(res);
          bvFillProfilesCard(card, res);
          if (typeof showToast === "function") showToast("Created profile: " + res.profile.name);
          window.bvConfirmModal(
            "Profile Created",
            "Profile \"" + res.profile.name + "\" created!\nSwitch to it now?",
            () => bvSwitchProfileSafe(res.profile.id, res.profile.name),
            null,
            { okLabel: "Switch Now", cancelLabel: "Stay Here" }
          );
        }).withFailureHandler((err) => {
          if (typeof showToast === "function") showToast("Create failed: " + (err.message || err));
        }).bvProfileCreate(name.trim());
      });
    };
    anchor.insertAdjacentElement("beforebegin", card);
    if (bvProfilesCache) bvFillProfilesCard(card, bvProfilesCache);
    bvRefreshProfiles();
  }

  function injectCalendarSettings() {
    if (window.__bvOfflineApp || window.__bvScriptable) {
      injectMobileDesktopOnlyNotice();
      return;
    }
    if (activePage() !== "settings") return;
    const connCard = document.querySelector(".bv-settings-connection");
    if (!connCard || document.getElementById("bv-calendar-card")) return;

    const card = document.createElement("div");
    card.id = "bv-calendar-card";
    card.className = "bv-settings-card";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">📅</div>
        <div>
          <h3>Calendar & Google Calendar Alerts</h3>
          <p class="bv-muted">Works on macOS, Windows, and Linux — Apple Calendar, Google Calendar, Outlook, Thunderbird, or any .ics calendar app.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <div class="bv-settings-inline" style="margin-top:0;flex-wrap:wrap;gap:8px;">
          <button type="button" class="btn btn-primary" id="bv-cal-sync-btn" style="display:none;">Sync to Apple Calendar</button>
          <button type="button" class="btn btn-primary" id="bv-cal-open-btn">Open .ics in Calendar App</button>
          <button type="button" class="btn" id="bv-cal-gcal-import-btn">Import into Google Calendar</button>
          <button type="button" class="btn" id="bv-cal-ics-btn">Export .ics</button>
          <button type="button" class="btn" id="bv-cal-import-ics-btn">Import .ics</button>
        </div>
        <p id="bv-cal-status" class="bv-settings-hint" role="status">
          Calendar name: <strong id="bv-cal-name-hint">BonusVault</strong> — includes 1-day-before and 9:00 AM reminders. User-added events and notes are preserved and synced to your cloud folder.
        </p>
        <div id="bv-cal-gcal-events" style="margin-top:12px;"></div>
        <details id="bv-cal-caldav-details" style="margin-top:10px;padding:10px 12px;border-radius:12px;background:var(--bv-raised,var(--surface,#1a1a1a));border:1px solid var(--bv-border,#333);">
          <summary style="cursor:pointer;font-weight:600;font-size:13px;color:var(--text,#f0f0f0);">CalDAV 2-Way Sync (Optional — iCloud / Fastmail / Nextcloud)</summary>
          <div style="margin-top:10px;display:flex;flex-direction:column;gap:8px;">
            <label class="bv-settings-check" style="font-size:12.5px;">
              <input type="checkbox" id="bv-caldav-enabled" /><span>Enable CalDAV 2-way sync (never overwrites user-added events)</span>
            </label>
            <input id="bv-caldav-url" type="url" placeholder="https://caldav.icloud.com/... or Nextcloud/Fastmail calendar URL" />
            <div style="display:flex;gap:8px;flex-wrap:wrap;">
              <input id="bv-caldav-user" type="text" placeholder="Username / Email" style="flex:1;min-width:160px;" />
              <input id="bv-caldav-pass" type="password" placeholder="App-specific password (stored locally only)" style="flex:1;min-width:180px;" />
            </div>
            <div class="bv-settings-inline" style="margin-top:2px;gap:8px;">
              <button type="button" class="btn btn-primary" id="bv-caldav-save">Save CalDAV</button>
              <button type="button" class="btn" id="bv-caldav-sync">Sync CalDAV Now</button>
            </div>
          </div>
        </details>
        <div id="bv-cal-macos-help" style="display:none;margin-top:12px;padding:12px 14px;border-radius:12px;background:var(--bv-raised,var(--surface,#1a1a1a));border:1px solid var(--bv-border,#333);font-size:12.5px;line-height:1.55;color:var(--muted,#aaa);">
          <div style="font-weight:700;color:var(--text,#f0f0f0);margin-bottom:6px;">One-time macOS iCloud Calendar setup</div>
          <ol style="margin:0;padding-left:18px;">
            <li>Open <strong>Calendar.app</strong> and choose <strong>File → New Calendar → iCloud</strong>.</li>
            <li>Name it the <strong>exact</strong> calendar name shown above (for example, <code>BonusVault - Personal</code> or <code>BonusVault - Partner</code>).</li>
            <li>Click <strong>Sync to Apple Calendar</strong> to update it and sync deadlines to iPhone, iPad, and Watch.</li>
          </ol>
        </div>
      </div>
    `;

    const status = card.querySelector("#bv-cal-status");
    const appleBtn = card.querySelector("#bv-cal-sync-btn");
    const openBtn = card.querySelector("#bv-cal-open-btn");
    const macHelp = card.querySelector("#bv-cal-macos-help");
    const evWrap = card.querySelector("#bv-cal-gcal-events");

    if (google.script.run.bvGetCalendarInfo) {
      google.script.run.withSuccessHandler((info) => {
        if (!info) return;
        const hint = card.querySelector("#bv-cal-name-hint");
        if (hint && info.calendarName) hint.textContent = info.calendarName;
        if (info.customEventCount > 0) {
          status.textContent = `Calendar name: ${info.calendarName || "BonusVault"} — ${info.customEventCount} custom user event(s) preserved & synced.`;
        }
        const cdEn = card.querySelector("#bv-caldav-enabled");
        const cdUrl = card.querySelector("#bv-caldav-url");
        const cdUser = card.querySelector("#bv-caldav-user");
        const cdPass = card.querySelector("#bv-caldav-pass");
        if (cdEn) cdEn.checked = !!info.caldavEnabled;
        if (cdUrl && info.caldavUrl) cdUrl.value = info.caldavUrl;
        if (cdUser && info.caldavUsername) cdUser.value = info.caldavUsername;
        if (cdPass && info.hasCaldavPassword) cdPass.placeholder = "Password saved locally (leave blank to keep)";
        if (info.appleCalendarSupported) {
          appleBtn.style.display = "";
          openBtn.classList.remove("btn-primary");
          macHelp.style.display = "";
        }
        const evs = Array.isArray(info.events) ? info.events : [];
        if (evs.length) {
          evWrap.innerHTML = `
            <details style="padding:10px 12px;border-radius:12px;background:var(--bv-raised,var(--surface,#1a1a1a));border:1px solid var(--bv-border,#333);">
              <summary style="cursor:pointer;font-weight:600;font-size:13px;color:var(--text,#f0f0f0);">Quick-add individual deadlines to Google Calendar (${evs.length})</summary>
              <div style="margin-top:10px;display:flex;flex-direction:column;gap:6px;max-height:240px;overflow-y:auto;">
                ${evs.slice(0, 40).map((ev) => `
                  <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:6px 8px;border-radius:8px;background:var(--surface,#121212);font-size:12.5px;">
                    <div style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                      <strong style="color:var(--accent,#00ff9d);margin-right:6px;">${esc(ev.date)}</strong>${esc(ev.title.replace(/^BonusVault\s*/i, ""))}
                    </div>
                    <button type="button" class="btn bv-gcal-link-btn" data-url="${esc(ev.googleUrl)}" style="padding:4px 10px;font-size:11.5px;white-space:nowrap;">+ Google Cal</button>
                  </div>
                `).join("")}
              </div>
            </details>
          `;
          evWrap.querySelectorAll(".bv-gcal-link-btn").forEach((b) => {
            b.onclick = () => google.script.run.bvOpenUrl(b.dataset.url);
          });
        }
      }).bvGetCalendarInfo();
    }

    appleBtn.onclick = () => {
      appleBtn.disabled = true;
      status.textContent = "Syncing deadlines to Apple Calendar…";
      google.script.run.withSuccessHandler((res) => {
        appleBtn.disabled = false;
        status.textContent = res.message || "Synced to Apple Calendar.";
        if (typeof showToast === "function") showToast(res.message || "Calendar synced");
      }).withFailureHandler((err) => {
        appleBtn.disabled = false;
        status.textContent = "Sync failed: " + (err.message || err);
        if (typeof showToast === "function") showToast("Calendar sync failed");
      }).bvSyncAppleCalendar();
    };

    openBtn.onclick = () => {
      google.script.run.withSuccessHandler((res) => {
        status.textContent = (res && res.message) || "Opened BonusVault.ics.";
      }).withFailureHandler((err) => {
        status.textContent = "Could not open .ics: " + (err.message || err);
      }).bvOpenIcsInCalendarApp();
    };

    card.querySelector("#bv-cal-gcal-import-btn").onclick = () => {
      google.script.run.withSuccessHandler((res) => {
        status.textContent = (res && res.message) || "Opened Google Calendar Import.";
        if (typeof showToast === "function") showToast("Google Calendar Import opened");
      }).withFailureHandler((err) => {
        status.textContent = "Error: " + (err.message || err);
      }).bvOpenGoogleCalendarImport();
    };

    card.querySelector("#bv-cal-ics-btn").onclick = () => {
      google.script.run.withSuccessHandler((res) => {
        status.textContent = res.message || "Exported BonusVault.ics.";
        if (typeof showToast === "function") showToast("Exported BonusVault.ics");
      }).withFailureHandler((err) => {
        status.textContent = "Export failed: " + (err.message || err);
      }).bvExportCalendarICS();
    };

    const importIcsBtn = card.querySelector("#bv-cal-import-ics-btn");
    if (importIcsBtn) {
      importIcsBtn.onclick = () => {
        google.script.run.withSuccessHandler((res) => {
          if (res && res.message) status.textContent = res.message;
          if (res && res.ok && typeof showToast === "function") showToast(res.message || "Imported .ics");
        }).withFailureHandler((err) => {
          status.textContent = "Import failed: " + (err.message || err);
        }).bvImportCalendarICS();
      };
    }

    const cdSaveBtn = card.querySelector("#bv-caldav-save");
    const cdSyncBtn = card.querySelector("#bv-caldav-sync");
    if (cdSaveBtn) {
      cdSaveBtn.onclick = () => {
        google.script.run.withSuccessHandler((res) => {
          status.textContent = (res && res.message) || "CalDAV settings saved.";
          if (typeof showToast === "function") showToast("CalDAV settings saved");
        }).withFailureHandler((err) => {
          status.textContent = "CalDAV save failed: " + (err.message || err);
        }).bvSaveCaldavSettings({
          enabled: !!card.querySelector("#bv-caldav-enabled").checked,
          url: card.querySelector("#bv-caldav-url").value.trim(),
          username: card.querySelector("#bv-caldav-user").value.trim(),
          password: card.querySelector("#bv-caldav-pass").value,
        });
      };
    }
    if (cdSyncBtn) {
      cdSyncBtn.onclick = () => {
        cdSyncBtn.disabled = true;
        status.textContent = "Syncing with CalDAV (preserving custom events)…";
        google.script.run.withSuccessHandler((res) => {
          cdSyncBtn.disabled = false;
          status.textContent = (res && res.message) || "CalDAV synced.";
          if (typeof showToast === "function") showToast("CalDAV synced");
        }).withFailureHandler((err) => {
          cdSyncBtn.disabled = false;
          status.textContent = "CalDAV sync failed: " + (err.message || err);
        }).bvSyncCaldavNow();
      };
    }

    connCard.insertAdjacentElement("afterend", card);
  }

  // ============================================================================
  // 11. Plain-English Direct Deposit Requirement Builder (Multiple DDs + Window)
  // ============================================================================
  function addDaysToISO(isoDate, days) {
    if (!isoDate) return "";
    const parts = isoDate.split("-").map(Number);
    if (parts.length !== 3) return "";
    const d = new Date(parts[0], parts[1] - 1, parts[2]);
    d.setDate(d.getDate() + Number(days));
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function enhanceDirectDepositBuilder() {
    const ddGroup = document.getElementById("bv-acc-dd-fields");
    const reqInput = document.getElementById("acc-ddRequired");
    const deadlineInput = document.getElementById("acc-ddDeadline");
    const openDateInput = document.getElementById("acc-openDate");
    if (!ddGroup || !reqInput || !deadlineInput || document.getElementById("bv-dd-builder")) return;

    // Clearer plain-English heading & labels
    const h4 = ddGroup.querySelector("h4");
    if (h4) h4.textContent = "Direct Deposit Requirement";
    const reqLabel = ddGroup.querySelector('label[for="acc-ddRequired"]');
    if (reqLabel) reqLabel.textContent = "Total Direct Deposit Required ($)";
    const dlLabel = ddGroup.querySelector('label[for="acc-ddDeadline"]');
    if (dlLabel) dlLabel.textContent = "Must Complete By (Deadline)";

    const builder = document.createElement("div");
    builder.id = "bv-dd-builder";
    builder.className = "bv-dd-builder";
    builder.innerHTML = `
      <div class="bv-dd-row">
        <div>
          <label for="bv-dd-count">How many direct deposits?</label>
          <select id="bv-dd-count" style="width:100%;margin:0;">
            <option value="1">1 direct deposit</option>
            <option value="2">2 direct deposits</option>
            <option value="3">3 direct deposits</option>
            <option value="4">4 direct deposits</option>
            <option value="5">5 direct deposits</option>
            <option value="6">6 direct deposits</option>
          </select>
        </div>
        <div>
          <label for="bv-dd-mode">Amount type</label>
          <select id="bv-dd-mode" style="width:100%;margin:0;">
            <option value="total">Total combined ($)</option>
            <option value="each">Each deposit ($)</option>
          </select>
        </div>
      </div>
      <div id="bv-dd-each-wrap" style="display:none;margin-bottom:12px;">
        <label for="bv-dd-each" style="display:block;font-size:11.5px;font-weight:600;color:var(--muted);margin:0 0 6px;">Minimum per deposit ($)</label>
        <input id="bv-dd-each" type="number" min="0" step="0.01" placeholder="e.g., 500" style="width:100%;margin:0;" />
      </div>
      <div>
        <span style="display:block;font-size:11.5px;font-weight:600;color:var(--muted);">Quick deadline from account open date:</span>
        <div class="bv-dd-chips">
          <button type="button" class="bv-dd-chip" data-days="30">+30 days</button>
          <button type="button" class="bv-dd-chip" data-days="60">+60 days</button>
          <button type="button" class="bv-dd-chip" data-days="90">+90 days</button>
          <button type="button" class="bv-dd-chip" data-days="120">+120 days</button>
          <button type="button" class="bv-dd-chip" data-days="180">+180 days</button>
        </div>
      </div>
      <div class="bv-dd-summary" id="bv-dd-summary">Enter a deposit amount and deadline to preview your requirement.</div>
    `;

    // Insert cleanly right before the helper note inside #bv-acc-dd-fields
    const help = ddGroup.querySelector(".bv-acc-help");
    if (help) ddGroup.insertBefore(builder, help);
    else ddGroup.appendChild(builder);

    const countEl = builder.querySelector("#bv-dd-count");
    const modeEl = builder.querySelector("#bv-dd-mode");
    const eachWrap = builder.querySelector("#bv-dd-each-wrap");
    const eachEl = builder.querySelector("#bv-dd-each");
    const summaryEl = builder.querySelector("#bv-dd-summary");

    function updateDDSummary() {
      const count = Math.max(1, parseInt(countEl.value, 10) || 1);
      const mode = modeEl.value;
      eachWrap.style.display = mode === "each" ? "" : "none";

      let total = parseFloat(reqInput.value) || 0;
      const each = parseFloat(eachEl.value) || 0;

      if (mode === "each") {
        total = each * count;
        reqInput.value = total > 0 ? String(total) : "";
      }

      const deadline = deadlineInput.value;
      if (total <= 0) {
        summaryEl.innerHTML = "Enter a deposit amount to preview your requirement.";
        return;
      }

      const amtText = mode === "each" && count > 1
        ? `<strong>${count} direct deposits</strong> of <strong>$${each.toLocaleString()} each</strong> ($${total.toLocaleString()} total)`
        : count > 1
          ? `<strong>$${total.toLocaleString()} total</strong> across <strong>${count} direct deposits</strong>`
          : `<strong>1 direct deposit</strong> of <strong>$${total.toLocaleString()}</strong>`;

      const dateText = deadline ? ` by <strong>${esc(deadline)}</strong>` : " (no deadline set yet)";
      summaryEl.innerHTML = `Requirement: ${amtText}${dateText}.`;
    }

    countEl.addEventListener("change", updateDDSummary);
    modeEl.addEventListener("change", () => {
      if (modeEl.value === "each" && !(parseFloat(eachEl.value) > 0)) {
        const curTotal = parseFloat(reqInput.value) || 0;
        const count = Math.max(1, parseInt(countEl.value, 10) || 1);
        if (curTotal > 0) eachEl.value = String(Math.round((curTotal / count) * 100) / 100);
      }
      updateDDSummary();
    });
    eachEl.addEventListener("input", updateDDSummary);
    reqInput.addEventListener("input", () => {
      if (modeEl.value === "total") updateDDSummary();
    });
    deadlineInput.addEventListener("change", updateDDSummary);
    deadlineInput.addEventListener("input", updateDDSummary);

    builder.querySelectorAll(".bv-dd-chip").forEach((chip) => {
      chip.onclick = () => {
        const base = (openDateInput && openDateInput.value) || todayISO();
        const target = addDaysToISO(base, Number(chip.dataset.days));
        if (target) {
          deadlineInput.value = target;
          updateDDSummary();
        }
      };
    });

    // Save structured multi-DD metadata inside Notes tag only when saving isn't altered
    const saveBtn = document.getElementById("modal-save-btn");
    if (saveBtn && !saveBtn.dataset.bvDdHooked) {
      saveBtn.dataset.bvDdHooked = "1";
      saveBtn.addEventListener("click", () => {
        const count = Math.max(1, parseInt(countEl.value, 10) || 1);
        const mode = modeEl.value;
        const each = parseFloat(eachEl.value) || 0;
        const notesEl = document.getElementById("acc-notes");
        const ddOn = document.getElementById("bv-acc-has-dd")?.checked;
        if (ddOn && count > 1 && notesEl) {
          const line = mode === "each" && each > 0
            ? `[DD: ${count}× $${each} each]`
            : `[DD: ${count} deposits]`;
          const cleaned = notesEl.value.replace(/\s*\[DD:[^\]]+\]/g, "").trim();
          notesEl.value = cleaned ? `${cleaned}\n${line}` : line;
        }
      }, true);
    }

    // Re-sync summary whenever the editor opens
    const modal = document.getElementById("acc-modal");
    if (modal && !modal.dataset.bvDdObs) {
      modal.dataset.bvDdObs = "1";
      new MutationObserver(() => {
        if (modal.style.display === "flex") {
          const notesEl = document.getElementById("acc-notes");
          const txt = (notesEl && notesEl.value) || "";
          const mEach = txt.match(/\[DD:\s*(\d+)\s*[×x]\s*\$?([\d.]+)\s*each\]/i);
          const mCnt = txt.match(/\[DD:\s*(\d+)\s*deposits?\]/i);
          if (mEach) {
            countEl.value = mEach[1];
            modeEl.value = "each";
            eachEl.value = mEach[2];
          } else if (mCnt) {
            countEl.value = mCnt[1];
            modeEl.value = "total";
          } else {
            countEl.value = "1";
            modeEl.value = "total";
            eachEl.value = "";
          }
          setTimeout(updateDDSummary, 20);
        }
      }).observe(modal, { attributes: true, attributeFilter: ["style"] });
    }

    updateDDSummary();
  }

  let bvObserver = null;
  let bvIsRunning = false;
  let bvLastPage = null;

  function bvCleanupStalePageArtifacts(page) {
    const content = document.getElementById("content");
    if (!content) return;
    if (page !== "taxes") {
      const ts = document.getElementById("bv-tax-summary-grid");
      if (ts) ts.remove();
    }
    if (!COMPACT_COLS[page]) {
      content.querySelectorAll(".bv-full-list").forEach((el) => el.remove());
    }
  }

  function bvTriggerPageFade() {
    const content = document.getElementById("content");
    if (!content) return;
    content.classList.remove("bv-page-entering");
    // Force a single clean reflow so the opacity fade restarts smoothly once per navigation
    void content.offsetWidth;
    content.classList.add("bv-page-entering");
    content.addEventListener("animationend", () => {
      content.classList.remove("bv-page-entering");
    }, { once: true });
  }

  // --- Modern Fluid Animations: sliding sidebar pill, segmented thumbs, card spotlight, stat roll-up ---
  function bvSyncNavPill() {
    const sidebar = document.querySelector(".sidebar");
    if (!sidebar) return;
    let pill = document.getElementById("bv-nav-pill");
    if (!pill) {
      pill = document.createElement("div");
      pill.id = "bv-nav-pill";
      sidebar.appendChild(pill);
    }
    const active = sidebar.querySelector(".nav-item.active");
    if (!active) {
      pill.style.opacity = "0";
      return;
    }
    const y = active.offsetTop;
    const h = active.offsetHeight;
    pill.style.left = active.offsetLeft + "px";
    pill.style.width = active.offsetWidth + "px";
    pill.style.height = h + "px";
    pill.style.transform = `translateY(${y}px)`;
    pill.style.opacity = "1";
  }

  function bvSyncSegThumbs() {
    document.querySelectorAll(".bv-dt-seg, .bv-inbox-tabs").forEach((grp) => {
      const active = grp.querySelector("button.active");
      if (!active) return;
      let thumb = grp.querySelector(":scope > .bv-seg-thumb");
      if (!thumb) {
        thumb = document.createElement("div");
        thumb.className = "bv-seg-thumb";
        grp.insertBefore(thumb, grp.firstChild);
        grp.classList.add("bv-has-thumb");
      }
      thumb.style.width = active.offsetWidth + "px";
      thumb.style.transform = `translateX(${active.offsetLeft}px)`;
    });
  }

  let bvSpotlightBound = false;
  const BV_FX_KEYS = [
    ["accounts", "Account & Portal Cards"],
    ["pending", "Dashboard: Pending Bonuses Card"],
    ["received", "Dashboard: Bonuses Received Card"],
    ["interventions", "Dashboard: Upcoming Interventions List"],
    ["transactions", "Transactions List"],
    ["fees", "Fee Tracker List"],
    ["transfers", "Planned Transfers List"],
    ["expected", "Expected Bonuses List"],
    ["planning", "Bonus Planning List"],
    ["reeligibility", "Account History & Re-eligibility List"],
    ["taxes", "Taxes List & Full View Cards (keeps tax colors)"],
  ];

  function loadHoverEffects() {
    let saved = {};
    try { saved = JSON.parse(localStorage.getItem("bvHoverEffects") || "{}") || {}; } catch (_) {}
    const out = {};
    BV_FX_KEYS.forEach(([k]) => { out[k] = saved[k] !== false; });
    return out;
  }

  function applyHoverEffects(fx) {
    const state = fx || loadHoverEffects();
    BV_FX_KEYS.forEach(([k]) => {
      document.documentElement.setAttribute(`data-bv-fx-${k}`, state[k] === false ? "off" : "on");
    });
  }

  function saveHoverEffects(fx) {
    try { localStorage.setItem("bvHoverEffects", JSON.stringify(fx)); } catch (_) {}
    applyHoverEffects(fx);
  }

  function injectHoverEffectsSettings(appearanceCard) {
    if (!appearanceCard || document.getElementById("bv-fx-settings")) return;
    const det = document.createElement("details");
    det.id = "bv-fx-settings";
    det.className = "bv-settings-details";
    det.style.margin = "16px 24px 20px";
    const fx = loadHoverEffects();
    det.innerHTML = `
      <summary>Hover Effects (${BV_FX_KEYS.filter(([k]) => fx[k]).length}/${BV_FX_KEYS.length} enabled)</summary>
      <div class="bv-settings-detail-content">
        <p class="bv-settings-hint" style="margin:0 0 12px;">Choose which cards and list rows show spotlight and highlight effects when hovered.</p>
        <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:10px;">
          ${BV_FX_KEYS.map(([k, label]) => `
            <label class="bv-settings-check">
              <input type="checkbox" data-bv-fx-key="${esc(k)}" ${fx[k] ? "checked" : ""} /><span>${esc(label)}</span>
            </label>
          `).join("")}
        </div>
        <div class="bv-settings-inline" style="margin-top:14px;gap:8px;">
          <button type="button" class="btn" id="bv-fx-all">Enable All</button>
          <button type="button" class="btn" id="bv-fx-none">Disable All</button>
        </div>
      </div>
    `;
    const summary = det.querySelector("summary");
    const syncSummary = (cur) => {
      summary.textContent = `Hover Effects (${BV_FX_KEYS.filter(([k]) => cur[k]).length}/${BV_FX_KEYS.length} enabled)`;
    };
    det.querySelectorAll("[data-bv-fx-key]").forEach((cb) => {
      cb.onchange = () => {
        const cur = loadHoverEffects();
        cur[cb.dataset.bvFxKey] = cb.checked;
        saveHoverEffects(cur);
        syncSummary(cur);
      };
    });
    det.querySelector("#bv-fx-all").onclick = () => {
      const cur = {};
      BV_FX_KEYS.forEach(([k]) => { cur[k] = true; });
      saveHoverEffects(cur);
      det.querySelectorAll("[data-bv-fx-key]").forEach((cb) => { cb.checked = true; });
      syncSummary(cur);
    };
    det.querySelector("#bv-fx-none").onclick = () => {
      const cur = {};
      BV_FX_KEYS.forEach(([k]) => { cur[k] = false; });
      saveHoverEffects(cur);
      det.querySelectorAll("[data-bv-fx-key]").forEach((cb) => { cb.checked = false; });
      syncSummary(cur);
    };
    appearanceCard.appendChild(det);
  }

  function bvPageToFxKey(page) {
    if (page === "expected-bonuses") return "expected";
    return page;
  }

  function bvBindCardSpotlight() {
    if (bvSpotlightBound) return;
    bvSpotlightBound = true;
    applyHoverEffects();
    let rafId = 0;
    let pendingCard = null;
    let pendingRow = null;
    let pendingNextRow = null;
    let pendingPreviewAlpha = 0;
    let pendingX = 0;
    let pendingY = 0;
    let lastMoveY = 0;
    let lastMoveT = 0;
    let smoothVy = 0; // px/ms, lightly smoothed vertical velocity
    let idleTimer = 0;
    let activeLayer = null;
    let activePreview = null;

    const hideLayer = () => {
      if (idleTimer) { clearTimeout(idleTimer); idleTimer = 0; }
      if (activeLayer) {
        activeLayer.classList.remove("visible");
        activeLayer = null;
      }
      if (activePreview) {
        activePreview.style.opacity = "0";
        activePreview = null;
      }
      smoothVy = 0;
    };

    const getRowLayer = (cardWrap) => {
      if (!cardWrap) return null;
      if (getComputedStyle(cardWrap).position === "static") {
        cardWrap.style.position = "relative";
      }
      let layer = cardWrap.querySelector(":scope > .bv-row-glow-layer");
      if (!layer) {
        layer = document.createElement("div");
        layer.className = "bv-row-glow-layer";
        layer.setAttribute("aria-hidden", "true");
        cardWrap.appendChild(layer);
      }
      return layer;
    };

    const getPreviewLayer = (cardWrap) => {
      if (!cardWrap) return null;
      if (getComputedStyle(cardWrap).position === "static") {
        cardWrap.style.position = "relative";
      }
      let layer = cardWrap.querySelector(":scope > .bv-row-preview-layer");
      if (!layer) {
        layer = document.createElement("div");
        layer.className = "bv-row-preview-layer";
        layer.setAttribute("aria-hidden", "true");
        cardWrap.appendChild(layer);
      }
      return layer;
    };

    const glowForRow = (row) => {
      const status = (row && row.dataset && row.dataset.bvStatus) || "";
      return status === "received" ? "#22c55e" :
        status === "expected" ? "#f59e0b" :
        status === "missed" ? "#ef4444" :
        status === "unknown" ? "#94a3b8" :
        "";
    };

    document.addEventListener("pointermove", (e) => {
      const now = performance.now();
      const dt = lastMoveT ? Math.max(1, Math.min(80, now - lastMoveT)) : 16;
      const instVy = lastMoveT ? (e.clientY - lastMoveY) / dt : 0;
      // Stronger EMA smoothing so slow drifting never jitters the preview on/off
      smoothVy = smoothVy * 0.72 + instVy * 0.28;
      lastMoveY = e.clientY;
      lastMoveT = now;

      const target = e.target;
      let tr = target && target.closest && target.closest("#content table tbody tr:not(.bv-dt-detail-row)");
      // When gliding across the tiny gap between rows inside a tbody, keep the overlay alive on the nearest row.
      if (!tr) {
        const tbody = target && target.closest && target.closest("#content table tbody");
        if (tbody) {
          const rows = Array.from(tbody.querySelectorAll("tr:not(.bv-dt-detail-row)"));
          let best = null;
          let bestDist = Infinity;
          rows.forEach((r) => {
            const rect = r.getBoundingClientRect();
            const d = e.clientY < rect.top ? rect.top - e.clientY : e.clientY > rect.bottom ? e.clientY - rect.bottom : 0;
            if (d < bestDist) { bestDist = d; best = r; }
          });
          if (best && bestDist <= 14) tr = best;
        }
      }
      if (tr) {
        const page = activePage();
        const fxKey = bvPageToFxKey(page);
        if (document.documentElement.getAttribute(`data-bv-fx-${fxKey}`) === "off") {
          hideLayer();
        } else {
          // Balanced 45ms predictive look-ahead (capped at 14px)
          const lead = Math.max(-14, Math.min(14, smoothVy * 45));
          const projectedY = e.clientY + lead;
          const rr = tr.getBoundingClientRect();
          // Hardcoded 30% predictive prefire with anti-flicker velocity hysteresis (ignores grandma-slow drift)
          let nextRow = null;
          let alpha = 0;
          const speed = Math.abs(smoothVy);
          const wasShowing = pendingNextRow !== null;
          const minSpeed = wasShowing ? 0.09 : 0.18;
          if (speed > minSpeed) {
            const sibling = smoothVy > 0 ? tr.nextElementSibling : tr.previousElementSibling;
            if (sibling && sibling.tagName === "TR" && !sibling.classList.contains("bv-dt-detail-row")) {
              const distToEdge = smoothVy > 0 ? Math.max(0, rr.bottom - e.clientY) : Math.max(0, e.clientY - rr.top);
              const threshold = Math.min(30, rr.height * 0.6);
              if (distToEdge <= threshold || (smoothVy > 0 && projectedY >= rr.bottom) || (smoothVy < 0 && projectedY <= rr.top)) {
                nextRow = sibling;
                const prox = 1 - Math.min(1, distToEdge / Math.max(1, threshold));
                const speedBoost = Math.min(0.35, speed * 0.45);
                const mult = 30 / 65;
                alpha = Math.min(0.55, (0.28 + prox * 0.35 + speedBoost) * mult);
              }
            }
          }
          pendingRow = tr;
          pendingNextRow = nextRow;
          pendingPreviewAlpha = alpha;
          pendingCard = null;
          pendingX = e.clientX;
          pendingY = e.clientY;
          if (idleTimer) clearTimeout(idleTimer);
          idleTimer = setTimeout(() => {
            if (activePreview) activePreview.style.opacity = "0";
            smoothVy = 0;
          }, 140);
        }
      } else {
        hideLayer();
        pendingRow = null;
        pendingNextRow = null;
        const card = target && target.closest && target.closest(".account-card, .bv-full-card, .bv-tax-year-card, #bv-dash-pending-card, #bv-dash-received-card, #upcoming-interventions-card .bv-intervention-row");
        if (!card) return;
        if (card.classList && card.classList.contains("bv-intervention-row") && !card.dataset.bvUrgency) {
          const txt = (card.textContent || "").toLowerCase();
          if (txt.includes("past due") || txt.includes("overdue")) card.dataset.bvUrgency = "overdue";
          else if (/\b[0-3]\s*day/.test(txt) || txt.includes("today") || txt.includes("tomorrow")) card.dataset.bvUrgency = "soon";
          else card.dataset.bvUrgency = "normal";
        }
        pendingCard = card;
        pendingX = e.clientX;
        pendingY = e.clientY;
      }

      if (rafId) return;
      rafId = requestAnimationFrame(() => {
        rafId = 0;
        if (pendingRow && pendingRow.isConnected) {
          const wrap = pendingRow.closest(".card") || pendingRow.closest("table").parentElement;
          const layer = getRowLayer(wrap);
          const preview = getPreviewLayer(wrap);
          if (layer) {
            const wasHidden = !layer.classList.contains("visible");
            if (activeLayer && activeLayer !== layer) activeLayer.classList.remove("visible");
            activeLayer = layer;
            const wr = wrap.getBoundingClientRect();
            const rr = pendingRow.getBoundingClientRect();
            const left = Math.max(0, rr.left - wr.left);
            const top = rr.top - wr.top;
            const width = Math.max(0, rr.width);
            const height = Math.max(0, rr.height);
            const glow = glowForRow(pendingRow);
            if (glow) layer.style.setProperty("--bv-glow", glow);
            else layer.style.removeProperty("--bv-glow");
            if (wasHidden) layer.classList.add("bv-row-glow-instant");
            layer.style.transform = `translate3d(${left}px, ${top}px, 0)`;
            layer.style.width = `${width}px`;
            layer.style.height = `${height}px`;
            layer.style.setProperty("--mx", `${pendingX - rr.left}px`);
            layer.style.setProperty("--my", `${pendingY - rr.top}px`);
            layer.classList.add("visible");
            if (wasHidden) {
              void layer.offsetHeight;
              layer.classList.remove("bv-row-glow-instant");
            }
          }
          if (preview) {
            if (activePreview && activePreview !== preview) activePreview.style.opacity = "0";
            activePreview = preview;
            if (pendingNextRow && pendingNextRow.isConnected && pendingPreviewAlpha > 0.01) {
              const wr = wrap.getBoundingClientRect();
              const nr = pendingNextRow.getBoundingClientRect();
              const glow = glowForRow(pendingNextRow);
              if (glow) preview.style.setProperty("--bv-glow", glow);
              else preview.style.removeProperty("--bv-glow");
              preview.style.transform = `translate3d(${Math.max(0, nr.left - wr.left)}px, ${nr.top - wr.top}px, 0)`;
              preview.style.width = `${Math.max(0, nr.width)}px`;
              preview.style.height = `${Math.max(0, nr.height)}px`;
              preview.style.opacity = pendingPreviewAlpha.toFixed(3);
            } else {
              preview.style.opacity = "0";
            }
          }
          return;
        }
        if (pendingCard && pendingCard.isConnected) {
          const r = pendingCard.getBoundingClientRect();
          pendingCard.style.setProperty("--mx", `${pendingX - r.left}px`);
          pendingCard.style.setProperty("--my", `${pendingY - r.top}px`);
        }
      });
    }, { passive: true });

    document.addEventListener("pointerleave", hideLayer, true);
    window.addEventListener("scroll", hideLayer, true);
  }

  const bvStatTargets = new WeakMap();
  function bvAnimateStatRoll(el) {
    if (!el) return;
    const raw = (el.textContent || "").trim();
    const m = raw.match(/^\$([\d,]+(?:\.\d{1,2})?)$/);
    if (!m) return;
    const next = parseFloat(m[1].replace(/,/g, ""));
    if (!Number.isFinite(next)) return;
    const prev = bvStatTargets.get(el);
    if (prev === next) return;
    bvStatTargets.set(el, next);
    if (prev === undefined || el.dataset.bvRolling === "1") return;
    const start = performance.now();
    const dur = 520;
    el.dataset.bvRolling = "1";
    const step = (now) => {
      const t = Math.min(1, (now - start) / dur);
      const eased = 1 - Math.pow(1 - t, 3);
      const cur = prev + (next - prev) * eased;
      el.textContent = "$" + cur.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
      if (t < 1) requestAnimationFrame(step);
      else {
        el.textContent = raw;
        delete el.dataset.bvRolling;
      }
    };
    requestAnimationFrame(step);
  }

  // --- After-close re-eligibility duration mode ---
  function enhanceReeligibilityAfterCloseMode() {
    const sel = document.getElementById("acc-reEligibleMode");
    if (!sel) return;
    if (!sel.querySelector('option[value="after_close"]')) {
      const opt = document.createElement("option");
      opt.value = "after_close";
      opt.textContent = "Number of days after account closing";
      const manualOpt = sel.querySelector('option[value="manual"]');
      if (manualOpt) sel.insertBefore(opt, manualOpt);
      else sel.appendChild(opt);
    }

    const daysLabel = document.querySelector('label[for="acc-reEligibleWait"]');
    const daysWrap = document.getElementById("acc-reEligibleDaysWrap");
    const manualWrap = document.getElementById("acc-reEligibleManualWrap");
    const calcEl = document.getElementById("acc-reEligibleCalculated");
    const waitEl = document.getElementById("acc-reEligibleWait");
    const closeEl = document.getElementById("acc-actualCloseDate");

    const syncUI = () => {
      const mode = sel.value;
      if (mode === "after_close") {
        if (daysWrap) daysWrap.style.display = "";
        if (manualWrap) manualWrap.style.display = "none";
        if (daysLabel) daysLabel.textContent = "Re-eligible Wait (Days after closing)";
        const days = parseInt((waitEl && waitEl.value) || "0", 10) || 0;
        const closed = (closeEl && closeEl.value) || "";
        if (calcEl) {
          if (!days) {
            calcEl.textContent = "Enter the number of days to wait after closing.";
          } else if (!closed) {
            calcEl.textContent = `Starts once closed (${days} day${days === 1 ? "" : "s"} after actual close date).`;
          } else {
            const target = addDaysToISO(closed, days);
            calcEl.textContent = target ? `Re-eligible on: ${target} (${days} day${days === 1 ? "" : "s"} after close ${closed})` : "";
          }
        }
      } else if (mode === "days" && daysLabel) {
        daysLabel.textContent = "Re-eligible Wait (Days after opening)";
      }
    };

    if (!sel.dataset.bvAfterCloseBound) {
      sel.dataset.bvAfterCloseBound = "1";
      sel.addEventListener("change", () => setTimeout(syncUI, 0));
      if (waitEl) waitEl.addEventListener("input", () => setTimeout(syncUI, 0));
      if (closeEl) closeEl.addEventListener("change", () => setTimeout(syncUI, 0));
      if (closeEl) closeEl.addEventListener("input", () => setTimeout(syncUI, 0));
    }
    if (typeof window.toggleReEligibleMode === "function" && !window.toggleReEligibleMode.__bvACWrapped) {
      const origToggle = window.toggleReEligibleMode;
      const wrapped = function () {
        const r = origToggle.apply(this, arguments);
        syncUI();
        return r;
      };
      wrapped.__bvACWrapped = true;
      window.toggleReEligibleMode = wrapped;
    }
    if (typeof window.updateReEligibleCalculated === "function" && !window.updateReEligibleCalculated.__bvACWrapped) {
      const origCalc = window.updateReEligibleCalculated;
      const wrapped = function () {
        const r = origCalc.apply(this, arguments);
        syncUI();
        return r;
      };
      wrapped.__bvACWrapped = true;
      window.updateReEligibleCalculated = wrapped;
    }
    syncUI();
  }

  // ============================================================================
  // Responsive Mobile Navigation (Top Bar + 5-Tab Bar + More Sheet + 1-Row Footer)
  // ============================================================================
  const BV_MOBILE_PRIMARY_TABS = [
    { key: "dashboard", label: "Dashboard", icon: "🏠" },
    { key: "accounts", label: "Accounts", icon: "🏦" },
    { key: "planning", label: "Planning", icon: "📋" },
    { key: "taxes", label: "Taxes", icon: "🧾" },
  ];
  const BV_MOBILE_MORE_ITEMS = [
    { key: "transactions", label: "Transactions", icon: "💸", advanced: true },
    { key: "fees", label: "Fee Tracker", icon: "📅", advanced: true },
    { key: "transfers", label: "Planned Transfers", icon: "🔄", advanced: true },
    { key: "expected-bonuses", label: "Expected Bonuses", icon: "🎯", advanced: true },
    { key: "reeligibility", label: "History & Re-elig.", icon: "📖", advanced: true },
    { key: "inbox", label: "Media & Inbox", icon: "📥", isInbox: true },
    { key: "settings", label: "Settings", icon: "⚙️" },
    { key: "__new_profile__", label: "New Profile", icon: "➕", isAction: true },
  ];

  function bvCurrentMobileKey() {
    if (typeof bvInboxOpen !== "undefined" && bvInboxOpen) return "inbox";
    return activePage();
  }

  function bvSyncMobileProfileSelect(meta) {
    const sel = document.getElementById("bv-mobile-profile-sel");
    if (!sel || !meta || !Array.isArray(meta.profiles)) return;
    const sig = meta.activeProfile + "|" + meta.profiles.map((p) => p.id + ":" + p.name).join(",");
    if (sel.dataset.sig !== sig) {
      sel.dataset.sig = sig;
      sel.innerHTML = meta.profiles.map((p) => {
        const s = p.id === meta.activeProfile ? " selected" : "";
        return `<option value="${esc(p.id)}"${s}>${esc(p.name)}</option>`;
      }).join("");
    } else if (sel.value !== meta.activeProfile) {
      sel.value = meta.activeProfile;
    }
    sel.onchange = (e) => {
      const pid = e.target.value;
      const p = meta.profiles.find((x) => x.id === pid);
      if (pid === meta.activeProfile) return;
      bvSwitchProfileSafe(pid, p ? p.name : pid);
    };
  }

  function bvSetMoreDrawerOpen(open) {
    const ov = document.getElementById("bv-more-overlay");
    if (!ov) return;
    ov.classList.toggle("open", !!open);
  }

  function bvMobileNavigate(item) {
    bvSetMoreDrawerOpen(false);
    if (!item) return;
    if (item.key === "__new_profile__") {
      window.bvPromptModal("New Profile", "Profile name (e.g. Partner, Business):", "", (name) => {
        if (!name || !name.trim()) return;
        google.script.run.withSuccessHandler((res) => {
          if (res && res.profile) {
            bvRenderProfileSidebar(res);
            window.bvConfirmModal(
              "Profile Created",
              "Profile \"" + res.profile.name + "\" created!\nSwitch to it now?",
              () => bvSwitchProfileSafe(res.profile.id, res.profile.name),
              null,
              { okLabel: "Switch Now", cancelLabel: "Stay Here" }
            );
          }
        }).withFailureHandler((err) => {
          if (typeof showToast === "function") showToast("Create failed: " + (err.message || err));
        }).bvProfileCreate(name.trim());
      });
      return;
    }
    if (item.isInbox) {
      openInboxPage();
      window.scrollTo({ top: 0, behavior: "auto" });
      return;
    }
    if (typeof navigate === "function") {
      bvInboxOpen = false;
      navigate(item.key, item.advanced ? { allowAdvanced: true } : undefined);
      bvSyncMobileNavState(item.key);
      window.scrollTo({ top: 0, behavior: "auto" });
    }
  }

  function bvSyncMobileNavState(explicitKey) {
    const key = explicitKey || bvCurrentMobileKey();
    const isPrimary = BV_MOBILE_PRIMARY_TABS.some((t) => t.key === key);
    const isMore = BV_MOBILE_MORE_ITEMS.some((t) => !t.isAction && t.key === key && t.key !== "settings");
    document.querySelectorAll("#bv-bottom-tabs .bv-btab").forEach((btn) => {
      const bk = btn.dataset.bvMtab;
      if (bk === "__more__") btn.classList.toggle("active", !isPrimary && (isMore || key === "settings"));
      else btn.classList.toggle("active", bk === key);
    });
    document.querySelectorAll("#bv-more-overlay .bv-more-item").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.bvMkey === key);
    });
    const setBtn = document.getElementById("bv-mobile-settings-btn");
    if (setBtn) setBtn.classList.toggle("active", key === "settings");
    const brand = document.getElementById("bv-mobile-brand");
    const logo = document.getElementById("bv-website-logo");
    if (brand && logo && logo.textContent.trim()) {
      brand.textContent = logo.textContent.trim();
    }
    if (document.body) {
      document.body.classList.toggle("bv-scriptable", !!window.__bvScriptable);
    }
  }

  function bvEnsureMobileChrome() {
    if (!document.body) return;
    if (document.body) document.body.classList.toggle("bv-scriptable", !!window.__bvScriptable);

    if (!document.getElementById("bv-mobile-topbar")) {
      const bar = document.createElement("header");
      bar.id = "bv-mobile-topbar";
      const brandName = (document.getElementById("bv-website-logo") || {}).textContent || "BonusVault";
      bar.innerHTML = `
        <div id="bv-mobile-brand" role="button" tabindex="0" aria-label="Go to Dashboard">${esc(brandName.trim() || "BonusVault")}</div>
        <div id="bv-mobile-right">
          <select id="bv-mobile-profile-sel" aria-label="Switch BonusVault profile"></select>
          <button type="button" id="bv-mobile-settings-btn" aria-label="Settings" title="Settings">⚙️</button>
        </div>
      `;
      bar.querySelector("#bv-mobile-brand").onclick = () => bvMobileNavigate({ key: "dashboard" });
      bar.querySelector("#bv-mobile-settings-btn").onclick = () => bvMobileNavigate({ key: "settings" });
      document.body.insertBefore(bar, document.body.firstChild);
    }

    if (!document.getElementById("bv-bottom-tabs")) {
      const tabs = document.createElement("nav");
      tabs.id = "bv-bottom-tabs";
      tabs.setAttribute("aria-label", "Primary navigation");
      BV_MOBILE_PRIMARY_TABS.forEach((t) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "bv-btab";
        b.dataset.bvMtab = t.key;
        b.innerHTML = `<span class="bv-btab-ico" aria-hidden="true">${t.icon}</span><span>${esc(t.label)}</span>`;
        b.onclick = () => bvMobileNavigate(t);
        tabs.appendChild(b);
      });
      const moreBtn = document.createElement("button");
      moreBtn.type = "button";
      moreBtn.className = "bv-btab";
      moreBtn.dataset.bvMtab = "__more__";
      moreBtn.innerHTML = `<span class="bv-btab-ico" aria-hidden="true">☰</span><span>More</span>`;
      moreBtn.onclick = () => bvSetMoreDrawerOpen(true);
      tabs.appendChild(moreBtn);
      document.body.appendChild(tabs);
    }

    if (!document.getElementById("bv-more-overlay")) {
      const ov = document.createElement("div");
      ov.id = "bv-more-overlay";
      ov.setAttribute("role", "dialog");
      ov.setAttribute("aria-modal", "true");
      ov.setAttribute("aria-label", "More pages");
      ov.innerHTML = `
        <div id="bv-more-sheet">
          <div class="bv-more-head">
            <h3 class="bv-more-title">All Pages</h3>
            <button type="button" class="bv-more-close" aria-label="Close menu">×</button>
          </div>
          <div class="bv-more-grid"></div>
        </div>
      `;
      const grid = ov.querySelector(".bv-more-grid");
      BV_MOBILE_MORE_ITEMS.forEach((it) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "bv-more-item";
        b.dataset.bvMkey = it.key;
        b.innerHTML = `<span aria-hidden="true">${it.icon}</span><span>${esc(it.label)}</span>${it.isInbox ? `<span id="bv-mobile-inbox-badge" class="bv-more-badge"></span>` : ""}`;
        b.onclick = () => bvMobileNavigate(it);
        grid.appendChild(b);
      });
      ov.querySelector(".bv-more-close").onclick = () => bvSetMoreDrawerOpen(false);
      ov.onclick = (e) => { if (e.target === ov) bvSetMoreDrawerOpen(false); };
      document.body.appendChild(ov);
    }

    if (bvProfilesCache) bvSyncMobileProfileSelect(bvProfilesCache);
    if (Array.isArray(bvInboxItems)) updateInboxBadge(bvInboxItems);
    bvSyncMobileNavState();
  }

  function bvEnsureAccFooterMoreBtn() {
    const actions = document.querySelector("#acc-modal .bv-acc-footer-actions");
    if (!actions || document.getElementById("bv-acc-more-btn")) return;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.id = "bv-acc-more-btn";
    btn.setAttribute("aria-label", "More account actions");
    btn.textContent = "⋯";
    btn.onclick = (e) => {
      e.stopPropagation();
      const rect = btn.getBoundingClientRect();
      const items = [];
      const nextBtn = document.getElementById("bv-acc-next");
      if (nextBtn && nextBtn.textContent.trim()) {
        items.push({ label: nextBtn.textContent.trim(), action: () => nextBtn.click() });
      }
      const incBtn = document.getElementById("bv-acc-view-income");
      if (incBtn && getComputedStyle(incBtn).display !== "none" && incBtn.style.display !== "none") {
        items.push({ label: incBtn.textContent.trim() || "View Income Event", action: () => incBtn.click() });
      }
      const delBtn = document.getElementById("modal-delete-btn");
      if (delBtn && delBtn.style.display !== "none") {
        if (items.length) items.push("---");
        items.push({ label: delBtn.textContent.trim() || "Delete", danger: true, action: () => delBtn.click() });
      }
      if (!items.length) return;
      showCtxMenu(rect.left, Math.max(12, rect.top - 10), items, btn);
    };
    actions.insertBefore(btn, actions.firstChild);
  }
  window.__bvSyncMobileNavState = bvSyncMobileNavState;

  function runEnhancements() {
    if (bvIsRunning) return;
    bvIsRunning = true;
    if (bvObserver) bvObserver.disconnect();
    try {
      const page = activePage();
      const contentEl = document.getElementById("content");
      if (contentEl) contentEl.dataset.bvPage = page;
      const pageChanged = bvLastPage !== null && page !== bvLastPage;
      if (pageChanged) {
        bvCleanupStalePageArtifacts(page);
        bvTriggerPageFade();
      }
      bvLastPage = page;
      bvCleanupStalePageArtifacts(page);

      loadCardScale();
      bvEnsureMobileChrome();
      bvEnsureAccFooterMoreBtn();
      injectSidebarSearch();
      injectInboxNav();
      buildCmdk();
      injectToolbar();
      injectCardScaleSettings();
      enhanceDirectDepositBuilder();
      enhanceReeligibilityAfterCloseMode();
      if (COMPACT_COLS[page]) applyCompactTable(page);
      enhanceLongNotes();
      function enhanceFeeTrackerActions() {
        if (activePage() !== "fees") return;
        const tbody = document.getElementById("fee-body");
        if (!tbody) return;
        const table = tbody.closest("table");
        if (!table) return;
        const headRow = table.querySelector("thead tr");
        if (headRow && !headRow.querySelector(".bv-fee-actions-th")) {
          const th = document.createElement("th");
          th.className = "bv-fee-actions-th";
          th.style.textAlign = "right";
          th.textContent = "Actions";
          headRow.appendChild(th);
        }
        const live = typeof accounts !== "undefined" && Array.isArray(accounts) ? accounts : [];
        const findFeeAcc = (tr) => {
          const cb = tr.querySelector('input[type="checkbox"]');
          const onch = cb ? (cb.getAttribute("onchange") || "") : "";
          const m = onch.match(/toggleFeeSatisfaction\(\s*['"]?([^,'"\)\s]+)['"]?/);
          if (m) {
            const byId = live.find((a) => String(a.id) === String(m[1]));
            if (byId) return byId;
          }
          const nameTxt = tr.children[0] ? tr.children[0].textContent.trim() : "";
          return live.find((a) => String(a.accountName || a.name || "").trim() === nameTxt) || null;
        };
        const buildFeeMenu = (acc) => {
          const isSat = !!(acc.feeSatisfied || acc.feeManuallySatisfied);
          return [
            { label: "Edit Requirement", shortcut: "Click", action: () => typeof editFeeRequirement === "function" && editFeeRequirement(acc.id) },
            { label: isSat ? "Mark Pending" : "Mark Satisfied", action: () => typeof toggleFeeSatisfaction === "function" && toggleFeeSatisfaction(acc.id, !isSat) },
            { label: "Edit Account", action: () => typeof editAccount === "function" && editAccount(acc.id) },
            { label: "+ New Planned Transfer", action: () => typeof newMonthlyTransfer === "function" && newMonthlyTransfer({ toAccountId: acc.id }) },
            { label: "Duplicate Account", action: () => window.bvDuplicateAccount(acc.id) },
            "---",
            {
              label: "Clear Requirement",
              danger: true,
              action: () => {
                const prev = {
                  feeRequirement: acc.feeRequirement,
                  feeFrequency: acc.feeFrequency,
                  feeRange: acc.feeRange,
                  feeSatisfied: acc.feeSatisfied,
                  feeManuallySatisfied: acc.feeManuallySatisfied,
                  feeSatisfiedDate: acc.feeSatisfiedDate,
                  feeSatisfiedPeriod: acc.feeSatisfiedPeriod,
                };
                const updated = Object.assign({}, acc, {
                  feeRequirement: "",
                  feeSatisfied: false,
                  feeManuallySatisfied: false,
                  feeSatisfiedDate: null,
                  feeSatisfiedPeriod: null,
                });
                google.script.run.withSuccessHandler(() => {
                  Object.assign(acc, updated);
                  if (typeof renderPage === "function") renderPage("fees");
                  showUndoToast("Fee requirement cleared", () => {
                    const restored = Object.assign({}, acc, prev);
                    google.script.run.withSuccessHandler(() => {
                      Object.assign(acc, prev);
                      if (typeof renderPage === "function") renderPage("fees");
                    }).updateAccount(restored);
                  });
                }).updateAccount(updated);
              },
            },
          ];
        };

        Array.from(tbody.querySelectorAll("tr")).forEach((tr) => {
          if (tr.dataset.bvFeeActionsBound === "1") return;
          const acc = findFeeAcc(tr);
          if (!acc) return;
          tr.dataset.bvFeeActionsBound = "1";
          const td = document.createElement("td");
          td.className = "bv-fee-actions-cell";
          const more = document.createElement("button");
          more.type = "button";
          more.className = "bv-row-menu-btn";
          more.setAttribute("aria-label", "Fee tracker row actions");
          more.title = "More actions (or right-click row)";
          more.textContent = "⋯";
          more.onclick = (e) => {
            e.stopPropagation();
            const r = more.getBoundingClientRect();
            showCtxMenu(r.right - 190, r.bottom + 6, buildFeeMenu(acc), e.currentTarget);
          };
          td.appendChild(more);
          tr.appendChild(td);
          tr.addEventListener("contextmenu", (e) => {
            e.preventDefault();
            e.stopPropagation();
            showCtxMenu(e.clientX, e.clientY, buildFeeMenu(acc));
          });
        });
      }

      enhanceTableContextMenus();
      enhanceFeeTrackerActions();
      enhanceUpcomingInterventions();
      enhanceDashboardClickGUI();
      enhanceAccountCards();
      enhanceAnnualTaxSummary();
      enhanceReeligibilityCountdowns();
      polishTaxesToolbar();
      localizeSpreadsheetLabels();
      bvBindCardSpotlight();
      bvSyncNavPill();
      bvSyncSegThumbs();
      if (page === "taxes") {
        bvAnimateStatRoll(document.getElementById("bv-counted"));
        bvAnimateStatRoll(document.getElementById("bv-forecast"));
      }
    } finally {
      const content = document.getElementById("content");
      if (bvObserver && content) bvObserver.observe(content, { childList: true, subtree: true });
      bvIsRunning = false;
    }
  }

  // --- Allow multiple guided-editor sections to stay open simultaneously ---
  function injectMobileDesktopOnlyNotice() {
    if (!(window.__bvOfflineApp || window.__bvScriptable)) return;
    if (activePage() !== "settings") return;
    const shell = document.querySelector(".bv-settings-shell");
    if (!shell) return;
    const excelCard = shell.querySelector(".bv-settings-connection");
    if (excelCard) excelCard.style.display = "none";
    const calCard = document.getElementById("bv-calendar-card");
    if (calCard) calCard.style.display = "none";
    const updCard = document.getElementById("bv-updates-card");
    if (updCard) updCard.style.display = "none";
    if (!document.getElementById("bv-mobile-desktop-only-card")) {
      const card = document.createElement("div");
      card.id = "bv-mobile-desktop-only-card";
      card.className = "bv-settings-card";
      card.innerHTML = `
        <div class="bv-settings-card-header">
          <div class="bv-settings-card-icon">💻</div>
          <div>
            <h3>Desktop-Only Settings</h3>
            <p class="bv-muted">Calendar sync, Excel workbooks (.xlsx), and App Updates are managed on your computer and stay automatically synced to iCloud.</p>
          </div>
        </div>
      `;
      if (excelCard && excelCard.nextSibling) shell.insertBefore(card, excelCard.nextSibling);
      else shell.appendChild(card);
    }
  }

  function bvWrapMultiOpenSections() {
    if (typeof window.bvAccOpenSection === "function" && !window.bvAccOpenSection.__bvMultiWrapped) {
      const wrapped = function (key) {
        const baseSecs = typeof BV_ACC_SECTIONS !== "undefined" ? BV_ACC_SECTIONS.slice() : ["basics", "requirements", "closing", "details"];
        if (!baseSecs.includes("screenshots")) baseSecs.push("screenshots");
        if (!baseSecs.includes("transfers")) baseSecs.push("transfers");
        const allSecs = baseSecs;
        if (!allSecs.includes(key)) return;
        const target = document.querySelector(`[data-bv-acc-section="${key}"]`);
        if (!target) return;
        const wasOpen = target.dataset.open === "true";
        const clickedHead = window.event && window.event.target && window.event.target.closest && window.event.target.closest(".bv-acc-section-head");
        const nextOpen = clickedHead ? !wasOpen : true;

        target.dataset.open = nextOpen ? "true" : "false";
        const head = target.querySelector(".bv-acc-section-head");
        if (head) head.setAttribute("aria-expanded", String(nextOpen));

        if (typeof bvAccActiveSection !== "undefined") bvAccActiveSection = key;
        allSecs.forEach((k) => {
          const nav = document.querySelector(`[data-bv-acc-nav="${k}"]`);
          if (nav) nav.dataset.selected = k === key ? "true" : "false";
        });
        const index = allSecs.indexOf(key);
        const label = document.getElementById("bv-acc-section-status");
        if (label) label.textContent = `Section ${index + 1} of ${allSecs.length}`;
        const next = document.getElementById("bv-acc-next");
        if (next) next.style.display = index === allSecs.length - 1 ? "none" : "inline-block";
        const allOpen = allSecs.every((k) => {
          const s = document.querySelector(`[data-bv-acc-section="${k}"]`);
          return s && s.dataset.open === "true";
        });
        const toggleBtn = document.getElementById("bv-acc-expand-all");
        if (toggleBtn) toggleBtn.textContent = allOpen ? "Collapse all" : "Expand all";
        if (key === "screenshots" && nextOpen) renderAccountEditorScreenshots();
        if (key === "transfers" && nextOpen) renderAccountEditorTransfers();
        if (nextOpen && !clickedHead) {
          target.scrollIntoView({ behavior: "smooth", block: "nearest" });
        }
      };
      wrapped.__bvMultiWrapped = true;
      window.bvAccOpenSection = wrapped;
    }
    if (typeof window.editAccount === "function" && !window.editAccount.__bvShotWrapped) {
      const origEdit = window.editAccount;
      const we = function () {
        const res = origEdit.apply(this, arguments);
        try {
          injectAccountScreenshotsSection();
          renderAccountEditorScreenshots();
          injectAccountTransfersSection();
          renderAccountEditorTransfers();
        } catch (_) {}
        return res;
      };
      we.__bvShotWrapped = true;
      window.editAccount = we;
    }
    if (typeof window.newAccount === "function" && !window.newAccount.__bvShotWrapped) {
      const origNew = window.newAccount;
      const wn = function () {
        const res = origNew.apply(this, arguments);
        try {
          injectAccountScreenshotsSection();
          renderAccountEditorScreenshots();
          injectAccountTransfersSection();
          renderAccountEditorTransfers();
        } catch (_) {}
        return res;
      };
      wn.__bvShotWrapped = true;
      window.newAccount = wn;
    }

    if (typeof window.bvgOpen === "function" && !window.bvgOpen.__bvMultiWrapped) {
      const wrappedG = function (kind, key, scroll = true) {
        const root = typeof bvgRoot === "function" ? bvgRoot(kind) : null;
        if (!root) return;
        const parts = Array.from(root.querySelectorAll("[data-bvg-section]"));
        const selected = parts.find((s) => s.dataset.bvgSection === key);
        if (!selected) return;
        const wasOpen = selected.dataset.open === "true";
        const clickedHead = window.event && window.event.target && window.event.target.closest && window.event.target.closest(".bv-acc-section-head");
        const nextOpen = clickedHead ? !wasOpen : true;

        selected.dataset.open = nextOpen ? "true" : "false";
        const head = selected.querySelector(".bv-acc-section-head");
        if (head) head.setAttribute("aria-expanded", String(nextOpen));
        if (typeof bvgUpdate === "function") bvgUpdate(kind, key);
        if (scroll && nextOpen && !clickedHead) {
          const area = root.querySelector("[data-bvg-scroll]");
          if (area) area.scrollTo({ top: Math.max(0, selected.offsetTop - area.offsetTop), behavior: "smooth" });
        }
      };
      wrappedG.__bvMultiWrapped = true;
      window.bvgOpen = wrappedG;
    }
  }

  function bvWrapRenderPipeline() {
    bvWrapMultiOpenSections();
    if (typeof window.renderPage === "function" && !window.renderPage.__bvWrapped) {
      const orig = window.renderPage;
      const wrapped = function (page) {
        // Always leave Media & Inbox state whenever any built-in page renders
        bvInboxOpen = false;
        const res = orig.apply(this, arguments);
        // Enhance SYNCHRONOUSLY in the same JS turn before the browser paints a single frame!
        try { runEnhancements(); } catch (_) {}
        return res;
      };
      wrapped.__bvWrapped = true;
      window.renderPage = wrapped;
    }
    if (typeof window.bvDrawIncome === "function" && !window.bvDrawIncome.__bvWrapped) {
      const origDraw = window.bvDrawIncome;
      const wrappedDraw = function () {
        const res = origDraw.apply(this, arguments);
        // Enhance Taxes rows SYNCHRONOUSLY before painting raw 15-column HTML
        try { runEnhancements(); } catch (_) {}
        return res;
      };
      wrappedDraw.__bvWrapped = true;
      window.bvDrawIncome = wrappedDraw;
    }
  }

  let timer = null;
  function schedule() {
    if (bvIsRunning) return;
    if (timer) cancelAnimationFrame(timer);
    timer = requestAnimationFrame(() => {
      timer = null;
      runEnhancements();
    });
  }

  // --- Desktop ClickGUI Draggable & Collapsible Dashboard Sections ---
  const BV_DASH_DEFAULT_ORDER = ["accounts", "bonuses", "interventions"];
  const BV_DASH_TITLES = {
    accounts: "Accounts & Portal Offers",
    bonuses: "Bonus Totals",
    interventions: "Upcoming Interventions",
  };
  let bvDashLayout = {
    order: BV_DASH_DEFAULT_ORDER.slice(),
    collapsed: { accounts: false, bonuses: false, interventions: false },
  };
  let bvDashLayoutLoaded = false;

  function bvSaveDashLayout(patch) {
    if (patch.order) bvDashLayout.order = patch.order.slice();
    if (patch.collapsed) bvDashLayout.collapsed = Object.assign({}, bvDashLayout.collapsed, patch.collapsed);
    try { localStorage.setItem("bv_dash_order_v1", JSON.stringify(bvDashLayout.order)); } catch (_) {}
    try { localStorage.setItem("bv_dash_collapsed_v1", JSON.stringify(bvDashLayout.collapsed)); } catch (_) {}
    if (typeof google !== "undefined" && google.script && google.script.run) {
      google.script.run.bvSaveDashboardLayout(patch);
    }
  }

  function bvLoadDashLayout() {
    if (bvDashLayoutLoaded) return;
    bvDashLayoutLoaded = true;
    const isNarrow = typeof window !== "undefined" && window.innerWidth < 860;
    let hasSavedOrder = false;
    try {
      const cached = JSON.parse(localStorage.getItem("bv_dash_order_v1") || "null");
      if (Array.isArray(cached) && cached.length) {
        const clean = cached.filter((k) => BV_DASH_DEFAULT_ORDER.includes(k));
        BV_DASH_DEFAULT_ORDER.forEach((k) => { if (!clean.includes(k)) clean.push(k); });
        bvDashLayout.order = clean;
        hasSavedOrder = true;
      }
      const cachedCol = JSON.parse(localStorage.getItem("bv_dash_collapsed_v1") || "null");
      if (cachedCol && typeof cachedCol === "object") {
        bvDashLayout.collapsed = Object.assign({}, bvDashLayout.collapsed, cachedCol);
      }
    } catch (_) {}
    if (!hasSavedOrder && isNarrow) {
      bvDashLayout.order = ["interventions", "bonuses", "accounts"];
    }
    if (!window.__bvOfflineApp && !window.__bvScriptable && typeof google !== "undefined" && google.script && google.script.run) {
      google.script.run.withSuccessHandler((res) => {
        if (!res) return;
        if (Array.isArray(res.order)) bvDashLayout.order = res.order.slice();
        if (res.collapsed && typeof res.collapsed === "object") bvDashLayout.collapsed = Object.assign({}, bvDashLayout.collapsed, res.collapsed);
        bvApplyDashLayoutToDom();
      }).bvGetDashboardLayout();
    }
  }

  function bvApplyDashLayoutToDom() {
    const stack = document.getElementById("bv-dash-stack");
    if (!stack) return;
    const byKey = {};
    stack.querySelectorAll(":scope > .bv-dash-panel").forEach((p) => { byKey[p.dataset.bvPanel] = p; });
    bvDashLayout.order.forEach((k) => {
      const el = byKey[k];
      if (!el) return;
      stack.appendChild(el);
      const isCol = !!(bvDashLayout.collapsed && bvDashLayout.collapsed[k]);
      el.classList.toggle("collapsed", isCol);
      const btn = el.querySelector(".bv-dash-chevron");
      if (btn) btn.setAttribute("aria-expanded", String(!isCol));
    });
  }

  function bvResetDashboardLayout() {
    const isNarrow = typeof window !== "undefined" && window.innerWidth < 860;
    bvSaveDashLayout({
      order: isNarrow ? ["interventions", "bonuses", "accounts"] : BV_DASH_DEFAULT_ORDER.slice(),
      collapsed: { accounts: false, bonuses: false, interventions: false },
    });
    bvApplyDashLayoutToDom();
    if (typeof showToast === "function") showToast("Dashboard layout reset");
  }

  function bvToggleDashPanel(panel) {
    const key = panel.dataset.bvPanel;
    const next = !panel.classList.contains("collapsed");
    panel.classList.toggle("collapsed", next);
    const btn = panel.querySelector(".bv-dash-chevron");
    if (btn) btn.setAttribute("aria-expanded", String(!next));
    const patch = {};
    patch[key] = next;
    bvSaveDashLayout({ collapsed: patch });
  }

  function bvGetScrollContainer(el) {
    let cur = el && el.parentElement;
    while (cur && cur !== document.body) {
      const ov = getComputedStyle(cur).overflowY;
      if ((ov === "auto" || ov === "scroll") && cur.scrollHeight > cur.clientHeight + 2) return cur;
      cur = cur.parentElement;
    }
    return document.scrollingElement || document.documentElement;
  }

  function bvComputeDashDropSlot(stack, panel, siblings, originIdx, dragTop, dragBottom, dy) {
    // Exact 10% edge-penetration directional snapping (zero scroll needed for tall cards!):
    // - Dragging UP: when the card's TOP edge penetrates 10% into a sibling from below -> slot BEFORE that sibling.
    // - Dragging DOWN: when the card's BOTTOM edge penetrates 10% into a sibling from above -> slot AFTER that sibling.
    const stackTop = stack.getBoundingClientRect().top;
    const movingUp = dy < -8;
    const movingDown = dy > 8;
    const allCount = siblings.length + 1;
    let slotIdx = originIdx; // 0 .. siblings.length (index in full list after insert)

    // Precompute sibling layout rects relative to stackTop (unaffected by scroll!)
    const sibRects = siblings.map((sib) => {
      const r = sib.getBoundingClientRect();
      return { sib, top: r.top - stackTop, bottom: r.bottom - stackTop, height: r.height };
    });

    if (movingUp) {
      // Check siblings strictly above originIdx (top -> bottom)
      for (let i = 0; i < Math.min(originIdx, sibRects.length); i++) {
        const sr = sibRects[i];
        const thresh = Math.max(12, sr.height * 0.10);
        if (dragTop <= sr.bottom - thresh) {
          slotIdx = i;
          break;
        }
      }
    } else if (movingDown) {
      // Check siblings strictly below originIdx (bottom -> top)
      for (let i = sibRects.length - 1; i >= originIdx; i--) {
        const sr = sibRects[i];
        const thresh = Math.max(12, sr.height * 0.10);
        if (dragBottom >= sr.top + thresh) {
          slotIdx = Math.min(allCount - 1, i + 1);
          break;
        }
      }
    }

    const targetBefore = slotIdx < sibRects.length ? sibRects[slotIdx].sib : null;
    let lineY = 0;
    if (targetBefore) {
      lineY = sibRects[slotIdx].top - 9;
    } else if (sibRects.length) {
      lineY = sibRects[sibRects.length - 1].bottom + 6;
    }
    return { slotIdx, targetBefore, lineY: Math.max(0, lineY) };
  }

  function bvBindDashDrag(panel, head, stack) {
    head.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return; // left button only; right-click collapses
      if (e.target.closest(".bv-dash-chevron")) return;
      const scroller = bvGetScrollContainer(stack);
      const startClientY = e.clientY;
      const startScrollTop = scroller ? scroller.scrollTop : 0;
      const initialPanels = Array.from(stack.querySelectorAll(":scope > .bv-dash-panel"));
      const originIdx = initialPanels.indexOf(panel);
      const siblings = initialPanels.filter((s) => s !== panel);
      const stackTop0 = stack.getBoundingClientRect().top;
      const panelRect0 = panel.getBoundingClientRect();
      const startPanelTopInStack = panelRect0.top - stackTop0;
      const panelHeight = panelRect0.height;

      let dragging = false;
      let dropLine = null;
      let lastClientY = startClientY;
      let committedSlot = originIdx;
      let committedTargetBefore = siblings[originIdx] || null;
      let autoScrollRaf = null;
      const pointerId = e.pointerId;

      function updateDragPosition() {
        const scrollDelta = (scroller ? scroller.scrollTop : 0) - startScrollTop;
        const dy = (lastClientY - startClientY) + scrollDelta;
        if (!dragging && Math.abs(dy) < 6) return;
        if (!dragging) {
          dragging = true;
          try { head.setPointerCapture(pointerId); } catch (_) {}
          panel.classList.add("bv-dragging");
          dropLine = document.createElement("div");
          dropLine.className = "bv-dash-drop-line";
          stack.appendChild(dropLine);
        }
        // Keep panel locked pixel-for-pixel to cursor even while container scrolls!
        panel.style.transform = `translateY(${dy}px)`;

        const dragTop = startPanelTopInStack + dy;
        const dragBottom = dragTop + panelHeight;
        const res = bvComputeDashDropSlot(stack, panel, siblings, originIdx, dragTop, dragBottom, dy);

        // Anti-return hysteresis: once you've pushed into another slot, don't bounce back to
        // originIdx unless you intentionally drag back near your exact starting position.
        if (res.slotIdx === originIdx && committedSlot !== originIdx && Math.abs(dy) >= 28) {
          return;
        }
        committedSlot = res.slotIdx;
        committedTargetBefore = res.targetBefore;
        dropLine.style.top = res.lineY + "px";
      }

      function stepAutoScroll() {
        if (!dragging || !scroller) { autoScrollRaf = null; return; }
        const edge = 52;
        const viewRect = scroller === document.scrollingElement || scroller === document.documentElement
          ? { top: 0, bottom: window.innerHeight }
          : scroller.getBoundingClientRect();
        let speed = 0;
        if (lastClientY < viewRect.top + edge) {
          speed = -Math.ceil(((viewRect.top + edge - lastClientY) / edge) * 9);
        } else if (lastClientY > viewRect.bottom - edge) {
          speed = Math.ceil(((lastClientY - (viewRect.bottom - edge)) / edge) * 9);
        }
        if (speed !== 0) {
          const prev = scroller.scrollTop;
          scroller.scrollTop += speed;
          if (scroller.scrollTop !== prev) updateDragPosition();
        }
        autoScrollRaf = requestAnimationFrame(stepAutoScroll);
      }

      function onMove(ev) {
        lastClientY = ev.clientY;
        updateDragPosition();
        if (dragging) {
          ev.preventDefault();
          if (!autoScrollRaf) autoScrollRaf = requestAnimationFrame(stepAutoScroll);
        }
      }

      function onScroll() {
        if (dragging) updateDragPosition();
      }

      function onUp(ev) {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onUp);
        if (scroller) scroller.removeEventListener("scroll", onScroll);
        window.removeEventListener("scroll", onScroll);
        if (autoScrollRaf) { cancelAnimationFrame(autoScrollRaf); autoScrollRaf = null; }
        if (!dragging) {
          // Pure single-click (no notable movement) expands/collapses the section cleanly
          if (ev && ev.type === "pointerup") bvToggleDashPanel(panel);
          return;
        }

        // Record visual positions before DOM reorder for smooth FLIP settle animation
        const panels = Array.from(stack.querySelectorAll(":scope > .bv-dash-panel"));
        const prevTops = new Map(panels.map((p) => [p, p.getBoundingClientRect().top]));
        panel.classList.remove("bv-dragging");
        panel.style.transform = "";
        if (dropLine) dropLine.remove();

        if (committedSlot !== originIdx) {
          if (committedTargetBefore) stack.insertBefore(panel, committedTargetBefore);
          else stack.appendChild(panel);
          const newOrder = Array.from(stack.querySelectorAll(":scope > .bv-dash-panel")).map((p) => p.dataset.bvPanel);
          bvSaveDashLayout({ order: newOrder });
        }

        // Smooth FLIP settle
        panels.forEach((p) => {
          const delta = prevTops.get(p) - p.getBoundingClientRect().top;
          if (!delta) return;
          p.style.transition = "none";
          p.style.transform = `translateY(${delta}px)`;
          requestAnimationFrame(() => {
            p.style.transition = "transform 0.26s cubic-bezier(0.16, 1, 0.3, 1)";
            p.style.transform = "";
          });
        });
      }

      window.addEventListener("pointermove", onMove, { passive: false });
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onUp);
      if (scroller) scroller.addEventListener("scroll", onScroll, { passive: true });
      window.addEventListener("scroll", onScroll, { passive: true });
    });

    head.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      bvToggleDashPanel(panel);
    });
  }

  function enhanceDashboardClickGUI() {
    if (activePage() !== "dashboard") return;
    const content = document.getElementById("content");
    if (!content) return;
    if (content.querySelector("#bv-dash-stack")) {
      bvApplyDashLayoutToDom();
      return;
    }
    const header = content.querySelector(":scope > .header");
    const interCard = content.querySelector("#upcoming-interventions-card");
    const dashGrid = content.querySelector("#dash-grid");
    const accountsCard = dashGrid ? dashGrid.closest(".card") : null;
    const statEl = content.querySelector(".stat");
    const bonusesRow = statEl ? statEl.closest("div[style*='grid']") : null;
    if (!header || !interCard || !accountsCard || !bonusesRow) return;

    bvLoadDashLayout();

    const stack = document.createElement("div");
    stack.id = "bv-dash-stack";
    stack.className = "bv-dash-stack";
    header.insertAdjacentElement("afterend", stack);

    const defs = [
      { key: "accounts", el: accountsCard },
      { key: "bonuses", el: bonusesRow },
      { key: "interventions", el: interCard },
    ];
    defs.forEach(({ key, el }) => {
      const panel = document.createElement("section");
      panel.className = "bv-dash-panel";
      panel.dataset.bvPanel = key;

      const head = document.createElement("div");
      head.className = "bv-dash-panel-head";
      head.innerHTML = `
        <div class="bv-dash-head-left">
          <span class="bv-dash-grip" aria-hidden="true">⋮⋮</span>
          <span class="bv-dash-title">${esc(BV_DASH_TITLES[key])}</span>
        </div>
        <button type="button" class="bv-dash-chevron" aria-label="Collapse or expand section" aria-expanded="true">▾</button>
      `;
      const chev = head.querySelector(".bv-dash-chevron");
      chev.onclick = (e) => {
        e.stopPropagation();
        bvToggleDashPanel(panel);
      };

      const bodyWrap = document.createElement("div");
      bodyWrap.className = "bv-dash-body-wrap";
      const bodyInner = document.createElement("div");
      bodyInner.className = "bv-dash-body-inner";
      bodyInner.appendChild(el);
      bodyWrap.appendChild(bodyInner);

      panel.appendChild(head);
      panel.appendChild(bodyWrap);
      bvBindDashDrag(panel, head, stack);
      stack.appendChild(panel);
    });

    bvApplyDashLayoutToDom();
  }

  // --- Sync on open + on-demand via Sync button (zero background polling) ---
  let bvLiveSyncPending = false;
  let bvPollInFlight = false;
  let bvFollowupTimer = null;
  let bvLastSyncLabel = "Sync on open / button";

  function bvSetSyncStatus(text) {
    bvLastSyncLabel = text;
    const el = document.getElementById("bv-inbox-sync-status");
    if (el) el.textContent = text;
  }

  function bvRunSyncPoll(manual, onDone, isFollowup) {
    if (window.__bvOfflineApp || window.__bvScriptable) { if (onDone) onDone(); return; }
    if (typeof google === "undefined" || !google.script || !google.script.run) { if (onDone) onDone(); return; }
    if (bvPollInFlight) { if (onDone) onDone(); return; }
    bvPollInFlight = true;
    if (manual && !isFollowup) {
      clearTimeout(bvFollowupTimer);
      bvFollowupTimer = null;
      bvSetSyncStatus("Waking iCloud…");
    }
    google.script.run
      .withFailureHandler((err) => {
        bvPollInFlight = false;
        bvSetSyncStatus("Sync error: " + ((err && err.message) || err));
        if (manual && !isFollowup && typeof showToast === "function") showToast("Sync check failed");
        if (onDone) onDone();
      })
      .withSuccessHandler((res) => {
        bvPollInFlight = false;
        const ts = (res && res.lastCheck) || new Date().toTimeString().slice(0, 8);
        const waiting = (res && res.icloudWaiting) || 0;
        if (res && res.error) {
          bvSetSyncStatus("Sync issue · " + ts);
        } else if (waiting > 0) {
          bvSetSyncStatus("Downloading " + waiting + " from iCloud…");
        } else {
          bvSetSyncStatus("Synced " + ts);
        }
        const hasNew = (res && res.changed) || bvLiveSyncPending;
        if (!hasNew) {
          // iCloud takes ~5-12s after brctl status wakes it up — do ONE quiet follow-up check after manual Sync
          if (manual && !isFollowup) {
            bvSetSyncStatus(waiting > 0 ? "Downloading " + waiting + " from iCloud… (rechecking in 10s)" : "Waiting for iCloud… (rechecking in 10s)");
            if (typeof showToast === "function") {
              showToast(waiting > 0 ? "Downloading " + waiting + " file(s) — rechecking in 10s…" : "Woke iCloud — rechecking in 10s…");
            }
            bvFollowupTimer = setTimeout(() => {
              bvFollowupTimer = null;
              bvRunSyncPoll(true, null, true);
            }, 10000);
          } else if (manual && isFollowup && typeof showToast === "function") {
            showToast(waiting > 0 ? "Still downloading " + waiting + " file(s) from iCloud" : "Up to date (checked " + ts + ")");
          }
          if (onDone) onDone();
          return;
        }
        clearTimeout(bvFollowupTimer);
        bvFollowupTimer = null;
        if (bvHasActiveEdit()) {
          if (!bvLiveSyncPending && typeof showToast === "function") {
            showToast("Phone changes ready — finish your edit to refresh");
          }
          bvLiveSyncPending = true;
          if (onDone) onDone();
          return;
        }
        bvLiveSyncPending = false;
        const nE = (res && res.edits) || 0;
        const nS = (res && res.shots) || 0;
        const parts = [];
        if (nE) parts.push(nE + " edit" + (nE === 1 ? "" : "s"));
        if (nS) parts.push(nS + " photo" + (nS === 1 ? "" : "s"));
        const msg = parts.length ? "Loading changes from phone (" + parts.join(", ") + ")…" : "Loading changes from phone…";
        const wasInbox = bvInboxOpen;
        const page = activePage();
        if (typeof showToast === "function") showToast(msg);
        if (nS > 0 && !wasInbox && page !== "inbox") refreshInboxBadge();
        if (typeof loadData === "function") {
          loadData(() => {
            if (wasInbox || page === "inbox") {
              openInboxPage();
            } else if (typeof renderPage === "function") {
              renderPage(page);
              const contentEl = document.getElementById("content");
              if (contentEl && !contentEl.innerHTML.trim() && typeof navigate === "function") {
                navigate("dashboard");
              }
            }
          });
        } else if (wasInbox || page === "inbox") {
          openInboxPage();
        }
        if (onDone) onDone();
      })
      .bvPollSyncNow();
  }

  function bvMaybeShowOnboarding() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (!window.google || !google.script || !google.script.run || !google.script.run.bvGetOnboardingState) return;
    google.script.run.withSuccessHandler((st) => {
      if (!st || st.onboardingCompleted) return;
      if (document.getElementById("bv-onboarding-modal")) return;
      const wrap = document.createElement("div");
      wrap.id = "bv-onboarding-modal";
      wrap.className = "bv-note-modal-backdrop";
      wrap.style.zIndex = "99999";
      const hasIcloud = !!(st.icloudDetected && st.icloudDetected.trim());
      wrap.innerHTML = `
        <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="Welcome to BonusVault" style="max-width:520px;">
          <div class="bv-note-modal-head">
            <div>
              <h3 style="font-size:20px;color:var(--accent,#00ff9d);">Welcome to BonusVault</h3>
              <div style="font-size:13px;color:var(--muted,#999);margin-top:4px;">Private, local-first bank bonus tracker — zero accounts or API keys required.</div>
            </div>
          </div>
          <div class="bv-note-modal-body" style="white-space:normal;display:flex;flex-direction:column;gap:14px;">
            <div>
              <label style="display:block;font-size:12.5px;font-weight:600;margin-bottom:5px;">Your first profile name</label>
              <input id="bv-ob-prof-name" type="text" placeholder="e.g., Personal" value="Personal" style="width:100%;" />
              <div style="font-size:11.5px;color:var(--muted,#888);margin-top:4px;">You can add unlimited profiles later (Partner, Business, etc.) from the sidebar.</div>
            </div>
            <div>
              <label style="display:block;font-size:12.5px;font-weight:600;margin-bottom:6px;">Cloud sync folder</label>
              ${hasIcloud ? `<label style="display:flex;align-items:center;gap:8px;font-size:13px;margin-bottom:6px;cursor:pointer;"><input type="radio" name="bv-ob-sync" value="icloud" checked /> Use iCloud Drive (auto-detected)</label>` : ""}
              <label style="display:flex;align-items:center;gap:8px;font-size:13px;margin-bottom:6px;cursor:pointer;"><input type="radio" name="bv-ob-sync" value="custom" ${!hasIcloud ? "checked" : ""} /> Pick a folder (Dropbox, OneDrive, Google Drive, Syncthing, Nextcloud)</label>
              <div id="bv-ob-custom-row" style="display:${!hasIcloud ? "flex" : "none"};gap:8px;margin-bottom:4px;">
                <input id="bv-ob-sync-path" type="text" placeholder="Select a synced folder…" style="flex:1;" />
                <button type="button" class="btn" id="bv-ob-browse">Browse…</button>
              </div>
              <div id="bv-ob-browse-hint" style="display:none;font-size:11.5px;color:var(--muted,#888);margin-bottom:8px;"></div>
              <label style="display:flex;align-items:center;gap:8px;font-size:13px;cursor:pointer;"><input type="radio" name="bv-ob-sync" value="local" /> Skip for now (local-only on this computer)</label>
            </div>
            <label style="display:flex;align-items:center;gap:10px;margin:0;font-size:13px;padding:10px 12px;border-radius:10px;background:var(--bv-raised,#1a1a1a);border:1px solid var(--bv-border,#333);cursor:pointer;color:var(--text,#f0f0f0);">
              <input type="checkbox" id="bv-ob-sample" style="width:18px;height:18px;margin:0;padding:0;flex:0 0 18px;" /><span>Load fictional sample data to explore BonusVault</span>
            </label>
          </div>
          <div class="bv-note-modal-foot">
            <button type="button" class="btn btn-primary" id="bv-ob-start" style="width:100%;">Get Started</button>
          </div>
        </div>
      `;
      document.body.appendChild(wrap);
      const customRow = wrap.querySelector("#bv-ob-custom-row");
      wrap.querySelectorAll('input[name="bv-ob-sync"]').forEach((r) => {
        r.onchange = () => { customRow.style.display = r.value === "custom" && r.checked ? "flex" : "none"; };
      });
      wrap.querySelector("#bv-ob-browse").onclick = () => {
        google.script.run.withSuccessHandler((res) => {
          if (res && res.ok && res.path) {
            wrap.querySelector("#bv-ob-sync-path").value = res.path;
            const hint = wrap.querySelector("#bv-ob-browse-hint");
            if (hint) {
              if (res.wasAutoNested) {
                hint.style.display = "block";
                hint.textContent = `Using a BonusVault subfolder inside ${res.isIcloud ? "iCloud Drive" : "that folder"} so your files stay organized.`;
              } else {
                hint.style.display = "none";
                hint.textContent = "";
              }
            }
          }
        }).bvPickFolder("Choose BonusVault Sync Folder");
      };
      wrap.querySelector("#bv-ob-start").onclick = () => {
        const modeEl = wrap.querySelector('input[name="bv-ob-sync"]:checked');
        const syncMode = modeEl ? modeEl.value : "local";
        const syncFolder = wrap.querySelector("#bv-ob-sync-path").value.trim();
        const profileName = wrap.querySelector("#bv-ob-prof-name").value.trim() || "Personal";
        const loadSampleData = wrap.querySelector("#bv-ob-sample").checked;
        wrap.querySelector("#bv-ob-start").disabled = true;
        google.script.run.withSuccessHandler(() => {
          wrap.remove();
          bvHardReload();
        }).withFailureHandler((e) => {
          wrap.querySelector("#bv-ob-start").disabled = false;
          if (typeof showToast === "function") showToast("Setup error: " + (e.message || e));
        }).bvCompleteOnboarding({ syncMode, syncFolder, profileName, loadSampleData });
      };
    }).bvGetOnboardingState();
  }

  // Cross-platform themed confirmation modal (replaces window.confirm(), which hangs or fails to block in Tauri WKWebView)
  window.bvConfirmModal = function (title, message, onConfirm, onCancel, opts) {
    const existing = document.getElementById("bv-confirm-modal");
    if (existing) existing.remove();
    const o = opts || {};
    const okLabel = o.okLabel || "Confirm";
    const cancelLabel = o.cancelLabel || "Cancel";
    const danger = !!o.danger;
    const wrap = document.createElement("div");
    wrap.id = "bv-confirm-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.style.zIndex = "100000";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="${esc(title || "Confirm")}" style="max-width:440px;">
        <div class="bv-note-modal-head">
          <h3>${esc(title || "Confirm")}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body" style="white-space:pre-wrap;font-size:13.5px;line-height:1.5;color:var(--text,#f0f0f0);">${esc(message || "")}</div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-confirm-cancel">${esc(cancelLabel)}</button>
          <button type="button" class="btn ${danger ? "" : "btn-primary"}" id="bv-confirm-ok" ${danger ? 'style="background:#d93838;border-color:#d93838;color:#fff;"' : ""}>${esc(okLabel)}</button>
        </div>
      </div>
    `;
    let settled = false;
    const close = (confirmed) => {
      if (settled) return;
      settled = true;
      document.removeEventListener("keydown", onKey);
      wrap.remove();
      if (confirmed) {
        if (typeof onConfirm === "function") onConfirm();
      } else {
        if (typeof onCancel === "function") onCancel();
      }
    };
    const onKey = (e) => {
      if (e.key === "Escape") { e.preventDefault(); close(false); }
      else if (e.key === "Enter") { e.preventDefault(); close(true); }
    };
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(false); });
    wrap.querySelector(".bv-acc-close").onclick = () => close(false);
    wrap.querySelector("#bv-confirm-cancel").onclick = () => close(false);
    wrap.querySelector("#bv-confirm-ok").onclick = () => close(true);
    document.addEventListener("keydown", onKey);
    document.body.appendChild(wrap);
    setTimeout(() => { wrap.querySelector("#bv-confirm-ok").focus(); }, 15);
  };

  // Cross-platform themed input modal (replaces window.prompt(), which returns null in Tauri WKWebView)
  window.bvPromptModal = function (title, message, defaultValue, onSubmit) {
    const existing = document.getElementById("bv-prompt-modal");
    if (existing) existing.remove();
    const wrap = document.createElement("div");
    wrap.id = "bv-prompt-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.style.zIndex = "100000";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="${esc(title || "Input")}" style="max-width:440px;">
        <div class="bv-note-modal-head">
          <h3>${esc(title || "Input")}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body" style="white-space:pre-wrap;display:flex;flex-direction:column;gap:10px;">
          <div style="font-size:13px;color:var(--muted,#aaa);">${esc(message || "")}</div>
          <input type="text" id="bv-prompt-input" value="${esc(defaultValue || "")}" style="width:100%;" autocomplete="off" />
        </div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-prompt-cancel">Cancel</button>
          <button type="button" class="btn btn-primary" id="bv-prompt-ok">OK</button>
        </div>
      </div>
    `;
    const input = wrap.querySelector("#bv-prompt-input");
    const close = () => {
      document.removeEventListener("keydown", onKey);
      wrap.remove();
    };
    const submit = () => {
      const val = input.value;
      close();
      if (typeof onSubmit === "function") onSubmit(val);
    };
    const onKey = (e) => {
      if (e.key === "Escape") { e.preventDefault(); close(); }
      else if (e.key === "Enter") { e.preventDefault(); submit(); }
    };
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(); });
    wrap.querySelector(".bv-acc-close").onclick = close;
    wrap.querySelector("#bv-prompt-cancel").onclick = close;
    wrap.querySelector("#bv-prompt-ok").onclick = submit;
    document.addEventListener("keydown", onKey);
    document.body.appendChild(wrap);
    setTimeout(() => { input.focus(); input.select(); }, 15);
  };

  function bvLoadPlatformInfo() {
    if (!window.google || !google.script || !google.script.run || !google.script.run.bvGetPlatformInfo) return;
    google.script.run.withSuccessHandler((info) => {
      if (info) {
        window.__bvPlatformInfo = info;
        bvRefreshStorageButton();
      }
    }).bvGetPlatformInfo();
  }

  function bvInvokeTauri(cmd, args) {
    const inv =
      (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) ||
      (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke);
    if (typeof inv !== "function") return Promise.reject(new Error("Desktop updater unavailable."));
    return inv(cmd, args || {});
  }

  function bvShowUpdateModal(info) {
    const existing = document.getElementById("bv-update-modal");
    if (existing) existing.remove();
    const wrap = document.createElement("div");
    wrap.id = "bv-update-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.style.zIndex = "100001";
    const notesText = (info.notes || "").trim() || "A new version of BonusVault is ready to install.";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="Update Available" style="max-width:480px;">
        <div class="bv-note-modal-head">
          <h3>Update Available — v${esc(info.version || "")}</h3>
          <button type="button" class="bv-acc-close" aria-label="Close">×</button>
        </div>
        <div class="bv-note-modal-body" style="display:flex;flex-direction:column;gap:10px;white-space:normal;">
          <div style="font-size:13px;color:var(--muted,#aaa);">
            Current version: <strong>v${esc(info.currentVersion || "")}</strong> → New version: <strong>v${esc(info.version || "")}</strong>
          </div>
          <div style="max-height:220px;overflow:auto;padding:10px 12px;border-radius:10px;background:var(--bv-raised,#1a1a1a);border:1px solid var(--bv-border,#333);font-size:12.5px;line-height:1.5;white-space:pre-wrap;color:var(--text,#f0f0f0);">${esc(notesText)}</div>
          <div id="bv-upd-progress" style="display:none;font-size:12.5px;color:var(--accent,#00ff9d);"></div>
        </div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-upd-later">Later</button>
          <button type="button" class="btn btn-primary" id="bv-upd-install">Install &amp; Restart</button>
        </div>
      </div>
    `;
    const close = () => {
      document.removeEventListener("keydown", onKey);
      wrap.remove();
    };
    const onKey = (e) => { if (e.key === "Escape") { e.preventDefault(); close(); } };
    wrap.querySelector(".bv-acc-close").onclick = close;
    wrap.querySelector("#bv-upd-later").onclick = close;
    wrap.addEventListener("click", (e) => { if (e.target === wrap) close(); });
    wrap.querySelector("#bv-upd-install").onclick = () => {
      const btn = wrap.querySelector("#bv-upd-install");
      const later = wrap.querySelector("#bv-upd-later");
      const prog = wrap.querySelector("#bv-upd-progress");
      btn.disabled = true;
      later.disabled = true;
      btn.textContent = "Installing…";
      prog.style.display = "block";
      prog.textContent = "Downloading and installing update… BonusVault will restart automatically.";
      bvInvokeTauri("bv_install_update").catch((err) => {
        btn.disabled = false;
        later.disabled = false;
        btn.textContent = "Install & Restart";
        prog.style.color = "#ff6b6b";
        prog.textContent = "Update failed: " + (err && err.message ? err.message : String(err));
      });
    };
    document.addEventListener("keydown", onKey);
    document.body.appendChild(wrap);
  }

  function bvCheckForUpdate(manual, statusEl) {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (manual && statusEl) statusEl.textContent = "Checking for updates…";
    bvInvokeTauri("bv_check_update")
      .then((res) => {
        if (!res) return;
        if (res.available) {
          if (statusEl) statusEl.textContent = `Update available: v${res.version} (current: v${res.currentVersion})`;
          bvShowUpdateModal(res);
        } else if (res.ok) {
          if (statusEl) statusEl.textContent = `You're up to date (v${res.currentVersion || ""}).`;
          if (manual && typeof showToast === "function") showToast("BonusVault is up to date!");
        } else if (manual && statusEl) {
          statusEl.textContent = res.error || "Could not check for updates right now.";
        }
      })
      .catch((err) => {
        if (manual && statusEl) {
          statusEl.textContent = "Could not check for updates: " + (err && err.message ? err.message : String(err));
        }
      });
  }

  function bvConfirmManualUpdates(onConfirm, onCancel) {
    window.bvConfirmModal(
      "Are you sure you want Manual Updates?",
      "If you disable automatic update checks, BonusVault will NOT alert you about:\n\n" +
        "• Bug fixes and crash fixes\n" +
        "• Security fixes\n" +
        "• macOS, Windows, Linux, and cloud sync compatibility fixes\n\n" +
        "Even with automatic checks ON, BonusVault never installs anything silently — it always asks before downloading and restarting.\n\n" +
        "Switch to manual-only update checks anyway?",
      onConfirm,
      onCancel,
      { okLabel: "Use Manual Only", cancelLabel: "Keep Automatic (Recommended)" }
    );
  }

  function bvSaveUpdateMode(mode, onDone) {
    google.script.run
      .withSuccessHandler((res) => { if (typeof onDone === "function") onDone(res); })
      .withFailureHandler((e) => {
        if (typeof showToast === "function") showToast("Could not save update preference: " + (e.message || e));
      })
      .bvSetUpdateSettings(mode);
  }

  function bvShowUpdatePrefModal(currentVersion) {
    const existing = document.getElementById("bv-update-pref-modal");
    if (existing) existing.remove();
    const wrap = document.createElement("div");
    wrap.id = "bv-update-pref-modal";
    wrap.className = "bv-note-modal-backdrop";
    wrap.style.zIndex = "100000";
    wrap.innerHTML = `
      <div class="bv-note-modal-card" role="dialog" aria-modal="true" aria-label="Choose Update Mode" style="max-width:480px;">
        <div class="bv-note-modal-head">
          <h3>App Update Preference</h3>
        </div>
        <div class="bv-note-modal-body" style="display:flex;flex-direction:column;gap:10px;white-space:normal;font-size:13.5px;line-height:1.5;color:var(--text,#f0f0f0);">
          <p style="margin:0;">How would you like BonusVault${currentVersion ? ` (v${esc(currentVersion)})` : ""} to handle updates?</p>
          <div style="padding:10px 12px;border-radius:10px;background:var(--bv-raised,#1a1a1a);border:1px solid var(--bv-border,#333);font-size:12.5px;color:var(--muted,#bbb);">
            <strong style="color:var(--text,#f0f0f0);">Automatic Checks (Recommended):</strong> Quietly checks GitHub Releases on startup so you don't miss bug, sync, or security fixes. Always asks before installing.
          </div>
          <div style="font-size:12px;color:var(--muted,#999);">You can change this anytime in <strong>Settings → App Updates</strong>.</div>
        </div>
        <div class="bv-note-modal-foot">
          <button type="button" class="btn" id="bv-upref-manual">Manual Only</button>
          <button type="button" class="btn btn-primary" id="bv-upref-auto">Automatic (Recommended)</button>
        </div>
      </div>
    `;
    const close = () => wrap.remove();
    wrap.querySelector("#bv-upref-auto").onclick = () => {
      bvSaveUpdateMode("auto", () => {
        close();
        if (typeof showToast === "function") showToast("Automatic update checks enabled");
        setTimeout(() => bvCheckForUpdate(false), 1500);
      });
    };
    wrap.querySelector("#bv-upref-manual").onclick = () => {
      close();
      bvConfirmManualUpdates(
        () => {
          bvSaveUpdateMode("manual", () => {
            if (typeof showToast === "function") showToast("Manual-only updates saved");
          });
        },
        () => bvShowUpdatePrefModal(currentVersion)
      );
    };
    document.body.appendChild(wrap);
  }

  function bvMaybeCheckOrAskUpdates() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    if (!window.google || !google.script || !google.script.run || !google.script.run.bvGetUpdateSettings) return;
    // Let the first-run Setup Wizard finish first, then ask regardless of tutorial state.
    if (document.getElementById("bv-onboarding-modal")) {
      setTimeout(bvMaybeCheckOrAskUpdates, 1500);
      return;
    }
    google.script.run
      .withSuccessHandler((s) => {
        if (!s) return;
        if (!s.hasChosen) {
          bvShowUpdatePrefModal(s.currentVersion || "");
        } else if (s.mode === "auto") {
          setTimeout(() => bvCheckForUpdate(false), 1500);
        }
      })
      .bvGetUpdateSettings();
  }

  function injectUpdatesSettings() {
    if (window.__bvOfflineApp || window.__bvScriptable) {
      injectMobileDesktopOnlyNotice();
      return;
    }
    if (activePage() !== "settings") return;
    if (document.getElementById("bv-updates-card")) return;
    const shell = document.querySelector(".bv-settings-shell");
    if (!shell) return;
    const anchor = document.getElementById("bv-notifier-card") || document.getElementById("bv-calendar-card") || shell.lastElementChild;
    const card = document.createElement("div");
    card.id = "bv-updates-card";
    card.className = "bv-settings-card";
    card.innerHTML = `
      <div class="bv-settings-card-header">
        <div class="bv-settings-card-icon">⬆️</div>
        <div>
          <h3>App Updates</h3>
          <p class="bv-muted">Choose automatic startup checks or manual-only checking via GitHub Releases.</p>
        </div>
      </div>
      <div class="bv-settings-card-body">
        <div style="display:flex;flex-direction:column;gap:12px;">
          <label class="bv-settings-check">
            <input type="checkbox" id="bv-updates-auto-toggle" /><span>Automatically check for updates on startup (always asks before installing)</span>
          </label>
          <div class="bv-settings-inline" style="margin-top:0;gap:10px;">
            <button type="button" class="btn btn-primary" id="bv-check-updates-btn">Check for Updates</button>
            <span id="bv-updates-status" class="bv-settings-hint" style="margin:0;">Loading update settings…</span>
          </div>
        </div>
      </div>
    `;
    if (anchor) anchor.insertAdjacentElement("afterend", card);
    else shell.appendChild(card);

    const toggle = card.querySelector("#bv-updates-auto-toggle");
    const status = card.querySelector("#bv-updates-status");
    const refreshStatus = (s) => {
      if (!s) return;
      const isAuto = s.mode !== "manual";
      toggle.checked = isAuto;
      const ver = s.currentVersion || "";
      status.textContent = `Current version: v${ver} · Mode: ${isAuto ? "Automatic checks" : "Manual only"}`;
      // Also display a subtle version pill in the Settings header (Settings page only).
      if (ver && activePage() === "settings") {
        const hdr = document.querySelector("#content .header");
        if (hdr) {
          let badge = hdr.querySelector("#bv-settings-version-badge");
          if (!badge) {
            badge = document.createElement("span");
            badge.id = "bv-settings-version-badge";
            badge.style.cssText = "font-size:12px;font-weight:600;padding:4px 10px;border-radius:999px;background:var(--bv-raised,var(--surface,#1a1a1a));border:1px solid var(--bv-border,#333);color:var(--muted,#aaa);font-variant-numeric:tabular-nums;";
            hdr.appendChild(badge);
          }
          badge.textContent = `v${ver}`;
        }
      }
    };
    google.script.run.withSuccessHandler(refreshStatus).bvGetUpdateSettings();

    toggle.onchange = () => {
      if (toggle.checked) {
        bvSaveUpdateMode("auto", (res) => {
          google.script.run.withSuccessHandler(refreshStatus).bvGetUpdateSettings();
          if (typeof showToast === "function") showToast("Automatic update checks enabled");
        });
      } else {
        bvConfirmManualUpdates(
          () => {
            bvSaveUpdateMode("manual", () => {
              google.script.run.withSuccessHandler(refreshStatus).bvGetUpdateSettings();
              if (typeof showToast === "function") showToast("Manual-only updates saved");
            });
          },
          () => {
            toggle.checked = true;
          }
        );
      }
    };
    card.querySelector("#bv-check-updates-btn").onclick = () => bvCheckForUpdate(true, status);
  }

  function bvStartDesktopLiveSync() {
    if (window.__bvOfflineApp || window.__bvScriptable) return;
    bvLoadPlatformInfo();
    bvRunSyncPoll(false);
    bvMaybeShowOnboarding();
    setTimeout(bvMaybeCheckOrAskUpdates, 1200);
  }

  // --- Duplicate helpers for Transactions, Planned Transfers, and Fee Tracker (Accounts) ---
  window.bvDuplicateTransaction = function (id) {
    if (typeof transactions === "undefined") return;
    const src = transactions.find((t) => String(t.id) === String(id));
    if (!src) return;
    const copy = Object.assign({}, src);
    delete copy.id;
    google.script.run
      .withSuccessHandler(() => {
        if (typeof showToast === "function") showToast("Transaction duplicated");
        if (typeof checkAutoSatisfaction === "function") checkAutoSatisfaction(true);
      })
      .withFailureHandler((e) => typeof showToast === "function" && showToast("Duplicate failed: " + (e.message || e)))
      .createTransaction(copy);
  };

  window.bvDuplicateTransfer = function (id) {
    if (typeof monthlyTransfers === "undefined") return;
    const src = monthlyTransfers.find((t) => String(t.id) === String(id));
    if (!src) return;
    const copy = Object.assign({}, src);
    delete copy.id;
    delete copy.overdueDismissed;
    copy.satisfied = false;
    copy.manuallySatisfied = false;
    copy.satisfiedDate = null;
    copy.satisfiedPeriod = null;
    if (copy.description) copy.description = String(copy.description) + " (Copy)";
    google.script.run
      .withSuccessHandler(() => {
        if (typeof showToast === "function") showToast("Transfer duplicated");
        if (typeof loadData === "function") loadData(() => typeof renderPage === "function" && renderPage("transfers"));
      })
      .withFailureHandler((e) => typeof showToast === "function" && showToast("Duplicate failed: " + (e.message || e)))
      .createMonthlyTransfer(copy);
  };

  window.bvDuplicateAccount = function (id) {
    if (typeof accounts === "undefined") return;
    const src = accounts.find((a) => String(a.id) === String(id));
    if (!src) return;
    const copy = Object.assign({}, src);
    delete copy.id;
    const baseName = String(copy.accountName || copy.name || copy.bank || "Account");
    copy.accountName = baseName.endsWith(" (Copy)") ? baseName : baseName + " (Copy)";
    if (copy.name) copy.name = copy.accountName;
    copy.bonusReceived = false;
    copy.feeSatisfied = false;
    copy.feeManuallySatisfied = false;
    copy.feeSatisfiedDate = null;
    copy.feeSatisfiedPeriod = null;
    copy.feeOverdueDismissed = false;
    google.script.run
      .withSuccessHandler(() => {
        if (typeof showToast === "function") showToast("Account duplicated");
        if (typeof loadData === "function") loadData(() => typeof renderPage === "function" && renderPage(activePage()));
      })
      .withFailureHandler((e) => typeof showToast === "function" && showToast("Duplicate failed: " + (e.message || e)))
      .createAccount(copy);
  };

  // --- Global shortcuts: solo Right Shift -> floating Settings popup (lossless), Escape -> animated close ---
  let bvRshiftSolo = false;
  let bvRshiftDownAt = 0;
  let bvPrevFocusEl = null;
  let bvInertEls = [];
  let bvSettingsOverlayObs = null;

  function bvSetUnderlyingInert(makeInert) {
    if (makeInert) {
      bvInertEls = [];
      Array.from(document.body.children).forEach((el) => {
        if (el.id === "bv-settings-overlay" || el.id === "bv-confirm-modal" || el.id === "bv-prompt-modal" || el.id === "bv-update-modal" || el.id === "toast") return;
        if (!el.inert) {
          el.inert = true;
          bvInertEls.push(el);
        }
      });
    } else {
      bvInertEls.forEach((el) => { try { el.inert = false; } catch (_) {} });
      bvInertEls = [];
    }
  }

  function bvRunOverlaySettingsInjectors() {
    try { injectAppearancePolish(); } catch (_) {}
    try { injectStorageFoldersSettings(); } catch (_) {}
    try { injectSyncSettings(); } catch (_) {}
    try { injectCalendarSettings(); } catch (_) {}
    try { injectMobileDesktopOnlyNotice(); } catch (_) {}
    try { injectNotifierSettings(); } catch (_) {}
    try { injectUpdatesSettings(); } catch (_) {}
    try { injectProfilesSettings(); } catch (_) {}
  }

  window.bvCloseSettingsOverlay = function () {
    const ov = document.getElementById("bv-settings-overlay");
    if (!ov || ov.classList.contains("bv-modal-closing")) return;
    if (bvSettingsOverlayObs) { bvSettingsOverlayObs.disconnect(); bvSettingsOverlayObs = null; }
    ov.classList.add("bv-modal-closing");
    setTimeout(() => {
      ov.remove();
      bvSettingsOverlayOpen = false;
      bvSetUnderlyingInert(false);
      if (bvPrevFocusEl && bvPrevFocusEl.isConnected && typeof bvPrevFocusEl.focus === "function") {
        try { bvPrevFocusEl.focus(); } catch (_) {}
      }
      bvPrevFocusEl = null;
    }, 195);
  };

  window.bvOpenSettingsOverlay = function () {
    if (document.getElementById("bv-settings-overlay")) {
      window.bvCloseSettingsOverlay();
      return;
    }
    if (typeof renderSettings !== "function") return;
    bvPrevFocusEl = document.activeElement;
    bvSettingsOverlayOpen = true;
    const ov = document.createElement("div");
    ov.id = "bv-settings-overlay";
    ov.setAttribute("role", "dialog");
    ov.setAttribute("aria-modal", "true");
    ov.setAttribute("aria-label", "Settings");
    ov.innerHTML = `
      <div class="bv-settings-overlay-card">
        <div id="bv-settings-overlay-body"></div>
      </div>
      <button type="button" class="bv-settings-overlay-close" aria-label="Close Settings">×</button>
    `;
    ov.addEventListener("click", (e) => { if (e.target === ov) window.bvCloseSettingsOverlay(); });
    ov.querySelector(".bv-settings-overlay-close").onclick = () => window.bvCloseSettingsOverlay();
    document.body.appendChild(ov);
    bvSetUnderlyingInert(true);

    const body = ov.querySelector("#bv-settings-overlay-body");
    renderSettings(body);
    bvSettingsOverlayObs = new MutationObserver(() => {
      if (!bvSettingsOverlayOpen) return;
      bvRunOverlaySettingsInjectors();
    });
    bvSettingsOverlayObs.observe(body, { childList: true, subtree: true });
    setTimeout(bvRunOverlaySettingsInjectors, 80);
  };

  // Shared instant-clear helper with Undo toast (used by Fee Tracker, Upcoming Interventions & fee-edit-modal)
  window.bvClearFeeRequirement = function (acc) {
    if (!acc) return;
    const prev = {
      feeRequirement: acc.feeRequirement,
      feeFrequency: acc.feeFrequency,
      feeRange: acc.feeRange,
      feeSatisfied: acc.feeSatisfied,
      feeManuallySatisfied: acc.feeManuallySatisfied,
      feeSatisfiedDate: acc.feeSatisfiedDate,
      feeSatisfiedPeriod: acc.feeSatisfiedPeriod,
    };
    const updated = Object.assign({}, acc, {
      feeRequirement: "",
      feeRange: "",
      feeSatisfied: false,
      feeManuallySatisfied: false,
      feeSatisfiedDate: null,
      feeSatisfiedPeriod: null,
    });
    google.script.run.withSuccessHandler(() => {
      Object.assign(acc, updated);
      const pg = activePage();
      if (typeof renderPage === "function" && (pg === "fees" || pg === "dashboard")) renderPage(pg);
      if (typeof showUndoToast === "function") {
        showUndoToast("Fee requirement cleared", () => {
          Object.assign(acc, prev);
          google.script.run.withSuccessHandler(() => {
            const curPg = activePage();
            if (typeof renderPage === "function" && (curPg === "fees" || curPg === "dashboard")) renderPage(curPg);
          }).updateAccount(Object.assign({}, acc, prev));
        });
      }
    }).updateAccount(updated);
  };

  function bvAnimatedCloseTopModal() {
    const candidates = Array.from(document.querySelectorAll('.modal[style*="flex"], #bv-tour-overlay[style*="flex"]'))
      .filter((el) => el.offsetParent !== null && !el.classList.contains("bv-modal-closing"));
    const top = candidates[candidates.length - 1];
    if (!top) return false;
    top.classList.add("bv-modal-closing");
    setTimeout(() => {
      top.classList.remove("bv-modal-closing");
      const closeFn =
        top.id === "acc-modal" && typeof closeAccModal === "function" ? closeAccModal :
        top.id === "txn-modal" && typeof closeTxnModal === "function" ? closeTxnModal :
        top.id === "fee-edit-modal" && typeof closeFeeEditModal === "function" ? closeFeeEditModal :
        top.id === "bv-portal-modal" && typeof bvPortalClose === "function" ? bvPortalClose :
        top.id === "bv-tour-overlay" && typeof bvFinishTutorial === "function" ? bvFinishTutorial :
        null;
      if (closeFn) closeFn();
      else top.style.display = "none";
    }, 195);
    return true;
  }

  document.addEventListener("keydown", (e) => {
    if (e.code === "ShiftRight" && !e.repeat) {
      bvRshiftSolo = true;
      bvRshiftDownAt = Date.now();
      return;
    }
    if (bvRshiftSolo && e.code !== "ShiftRight") {
      bvRshiftSolo = false;
    }
    if (e.key === "Escape") {
      const tdModal = document.getElementById("bv-transfer-details-modal");
      if (tdModal) {
        e.preventDefault();
        e.stopPropagation();
        tdModal.remove();
        return;
      }
      const moreOv = document.getElementById("bv-more-overlay");
      if (moreOv && moreOv.classList.contains("open")) {
        e.preventDefault();
        e.stopPropagation();
        bvSetMoreDrawerOpen(false);
        return;
      }
      if (document.getElementById("bv-settings-overlay")) {
        e.preventDefault();
        e.stopPropagation();
        window.bvCloseSettingsOverlay();
        return;
      }
      if (bvAnimatedCloseTopModal()) {
        e.preventDefault();
        e.stopPropagation();
      }
    }
  }, true);

  document.addEventListener("keyup", (e) => {
    if (e.code === "ShiftRight") {
      const elapsed = Date.now() - bvRshiftDownAt;
      const shouldOpen = bvRshiftSolo && elapsed < 450;
      bvRshiftSolo = false;
      if (!shouldOpen) return;
      const ae = document.activeElement;
      if (ae && (ae.tagName === "INPUT" || ae.tagName === "TEXTAREA" || ae.isContentEditable)) return;
      if (typeof currentPage !== "undefined" && currentPage === "settings" && !bvInboxOpen && !bvSettingsOverlayOpen) return;
      window.bvOpenSettingsOverlay();
    }
  }, true);

  document.addEventListener("DOMContentLoaded", () => {
    const content = document.getElementById("content");
    if (content) bvObserver = new MutationObserver(schedule);
    bvWrapRenderPipeline();
    runEnhancements();
    setTimeout(() => { bvWrapRenderPipeline(); bvRefreshProfiles(); }, 180);
    setTimeout(() => { bvWrapRenderPipeline(); bvSyncNavPill(); }, 400);
    setTimeout(bvStartDesktopLiveSync, 2500);
    window.addEventListener("resize", () => {
      bvSyncNavPill();
      bvSyncSegThumbs();
    });
    document.addEventListener("click", (e) => {
      if (e.target && e.target.closest && e.target.closest(".sidebar .nav-item, .bv-dt-seg button, .bv-inbox-tabs button")) {
        bvSyncNavPill();
        requestAnimationFrame(() => {
          bvSyncNavPill();
          bvSyncSegThumbs();
        });
      }
    }, true);
  });
})();
