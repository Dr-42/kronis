import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.plasma5support as Plasma5Support

PlasmoidItem {
    id: root

    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    switchWidth: 220
    switchHeight: 220

    readonly property string apiBase: "http://127.0.0.1:11214"
    property bool isOnline: false
    property var activeBlock: null
    property var pendingAlert: null
    property string priorityDeviceName: ""
    property string locationZone: "desk"
    property var latestHrBpm: null
    property var latestBatteryPct: null
    property string latestMotion: ""
    property int dailySteps: 0
    property double dailyKcal: 0
    property bool gpsSuppressed: false
    property string staticZoneName: ""
    property double windowStartMs: 0
    property double windowEndMs: 0
    property double sunriseFrac: 6.25 / 24.0
    property double sunsetFrac: 17.75 / 24.0
    property string sunriseLabel: "06:15"
    property string sunsetLabel: "17:45"
    property var arcBlocks: []
    property var graphBreakdown: []
    property var graphDays: []
    property var quickLabels: [
        { "name": "coding", "label": "Coding", "color_hex": "#22c55e" },
        { "name": "study.pathology", "label": "Pathology", "color_hex": "#6c63ff" },
        { "name": "clinical.microscopy", "label": "Microscope", "color_hex": "#b0483d" },
        { "name": "study.anki", "label": "Anki", "color_hex": "#4f46e5" },
        { "name": "break.rest", "label": "Rest", "color_hex": "#84cc16" },
        { "name": "workout", "label": "Workout", "color_hex": "#16a34a" }
    ]
    property string elapsedText: "00h 00m 00s"
    property string compactTimerText: "00:00"
    property double clockOffsetMs: 0
    property bool requestInFlight: false
    property double lastRequestAtMs: 0
    property string ipcToken: ""
    property bool daemonBusy: false
    property string daemonNotice: ""
    property double lastTokenFetchAtMs: 0

    onArcBlocksChanged: if (typeof arcCanvas !== "undefined") arcCanvas.requestPaint()
    onGraphDaysChanged: if (typeof graphTrendCanvas !== "undefined") graphTrendCanvas.requestPaint()
    onExpandedChanged: if (expanded) root.fetchStatus()

    function formatDuration(ms) {
        if (ms < 0 || isNaN(ms)) return "00h 00m 00s";
        var totalSec = Math.floor(ms / 1000);
        var h = Math.floor(totalSec / 3600);
        var m = Math.floor((totalSec % 3600) / 60);
        var s = totalSec % 60;
        var hh = (h < 10 ? "0" : "") + h;
        var mm = (m < 10 ? "0" : "") + m;
        var ss = (s < 10 ? "0" : "") + s;
        return hh + "h " + mm + "m " + ss + "s";
    }

    function formatCompact(ms) {
        if (ms < 0 || isNaN(ms)) return "--:--";
        var totalSec = Math.floor(ms / 1000);
        var h = Math.floor(totalSec / 3600);
        var m = Math.floor((totalSec % 3600) / 60);
        var s = totalSec % 60;
        if (h > 0) {
            return h + ":" + (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s;
        }
        return (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s;
    }

    function formatStartClock(ms) {
        if (!ms) return "";
        var d = new Date(ms);
        var hh = (d.getHours() < 10 ? "0" : "") + d.getHours();
        var mm = (d.getMinutes() < 10 ? "0" : "") + d.getMinutes();
        return hh + ":" + mm;
    }

    function updateElapsed() {
        if (!activeBlock || !activeBlock.start_ms) {
            elapsedText = "No active block";
            compactTimerText = "IDLE";
            return;
        }
        var nowSynced = Date.now() + clockOffsetMs;
        var diff = Math.max(0, nowSynced - activeBlock.start_ms);
        elapsedText = formatDuration(diff);
        compactTimerText = formatCompact(diff);
    }

    function applyState(data) {
        isOnline = !!data.online;
        if (typeof data.now_ms === "number") {
            clockOffsetMs = data.now_ms - Date.now();
        }
        activeBlock = data.active_block || null;
        pendingAlert = data.pending_alert || null;
        priorityDeviceName = data.priority_device_name || "";
        locationZone = data.location_zone || "desk";
        latestHrBpm = data.latest_hr_bpm !== undefined ? data.latest_hr_bpm : null;
        latestBatteryPct = data.latest_battery_pct !== undefined ? data.latest_battery_pct : null;
        latestMotion = data.latest_motion_pattern || "";
        dailySteps = typeof data.daily_steps === "number" ? data.daily_steps : 0;
        dailyKcal = typeof data.daily_kcal === "number" ? data.daily_kcal : 0;
        gpsSuppressed = !!data.gps_suppressed;
        staticZoneName = data.static_zone || "";
        if (data.quick_labels && data.quick_labels.length > 0) {
            quickLabels = data.quick_labels;
        }
        windowStartMs = typeof data.window_start_ms === "number" ? data.window_start_ms : 0;
        windowEndMs = typeof data.window_end_ms === "number" ? data.window_end_ms : 0;
        if (typeof data.sunrise_frac === "number") sunriseFrac = data.sunrise_frac;
        if (typeof data.sunset_frac === "number") sunsetFrac = data.sunset_frac;
        if (data.sunrise_label) sunriseLabel = data.sunrise_label;
        if (data.sunset_label) sunsetLabel = data.sunset_label;
        arcBlocks = data.arc_blocks || [];
        graphBreakdown = data.graph_breakdown || [];
        graphDays = data.graph_days || [];
        updateElapsed();
        if (typeof arcCanvas !== "undefined") arcCanvas.requestPaint();
        if (typeof graphTrendCanvas !== "undefined") graphTrendCanvas.requestPaint();
    }

    function maxWeekDayMs() {
        var m = 3600000;
        for (var i = 0; i < graphDays.length; i++) {
            if ((graphDays[i].total_ms || 0) > m) m = graphDays[i].total_ms;
        }
        return m;
    }

    function formatShortHours(ms) {
        if (!ms || ms <= 0) return "0m";
        var mins = Math.round(ms / 60000);
        if (mins < 60) return mins + "m";
        return (ms / 3600000).toFixed(1) + "h";
    }

    function totalWeekHoursText() {
        var total = 0;
        for (var i = 0; i < graphDays.length; i++) {
            total += (graphDays[i].total_ms || 0);
        }
        return formatShortHours(total) + " · 7d";
    }

    function requestApi(method, pathAndQuery) {
        if (!root.ipcToken || root.ipcToken.length < 16) {
            root.readIpcToken();
            return;
        }
        var nowMs = Date.now();
        if (method === "GET" && requestInFlight && (nowMs - lastRequestAtMs) < 3500) {
            return;
        }
        requestInFlight = true;
        lastRequestAtMs = nowMs;
        var xhr = new XMLHttpRequest();
        xhr.timeout = 2500;
        xhr.open(method, apiBase + pathAndQuery);
        xhr.setRequestHeader("Authorization", "Bearer " + root.ipcToken);
        xhr.onreadystatechange = function() {
            if (xhr.readyState === XMLHttpRequest.DONE) {
                requestInFlight = false;
                if (xhr.status === 200) {
                    try {
                        var parsed = JSON.parse(xhr.responseText);
                        daemonBusy = false;
                        daemonNotice = "";
                        applyState(parsed);
                    } catch (e) {
                        isOnline = false;
                    }
                } else if (xhr.status === 401 || xhr.status === 403) {
                    root.ipcToken = "";
                    root.readIpcToken();
                    isOnline = false;
                } else {
                    isOnline = false;
                }
            }
        };
        xhr.ontimeout = function() {
            requestInFlight = false;
        };
        xhr.onerror = function() {
            requestInFlight = false;
            isOnline = false;
        };
        xhr.send();
    }

    function readIpcToken() {
        var nowMs = Date.now();
        if (nowMs - lastTokenFetchAtMs < 800) {
            return;
        }
        lastTokenFetchAtMs = nowMs;
        execLauncher.readToken();
    }

    function fetchStatus() {
        requestApi("GET", "/status?t=" + Date.now());
    }

    function triggerAiPass() {
        requestApi("POST", "/ai-pass?t=" + Date.now());
    }

    function switchBlock(label) {
        requestApi("POST", "/switch?label=" + encodeURIComponent(label));
    }

    function resolveAlert(id, accept) {
        requestApi("POST", "/resolve?id=" + encodeURIComponent(id) + "&accept=" + (accept ? "true" : "false"));
    }

    Component.onCompleted: {
        root.readIpcToken();
    }

    Timer {
        id: tokenRetryTimer
        interval: 750
        running: false
        repeat: true
        property int attempts: 0
        onTriggered: {
            attempts += 1;
            root.readIpcToken();
            if (root.isOnline || attempts >= 8) {
                attempts = 0;
                stop();
                if (!root.isOnline) {
                    root.daemonBusy = false;
                    root.daemonNotice = "Daemon not reachable on :11214";
                }
            }
        }
    }

    Plasma5Support.DataSource {
        id: execLauncher
        engine: "executable"
        connectedSources: []
        onNewData: function(sourceName, data) {
            var out = (data && data["stdout"]) ? String(data["stdout"]).trim() : "";
            if (sourceName.indexOf("KRONIS_READ_TOKEN") !== -1) {
                if (out.length >= 16) {
                    root.ipcToken = out;
                    root.fetchStatus();
                } else {
                    root.isOnline = false;
                }
            } else if (sourceName.indexOf("KRONIS_START_DAEMON") !== -1) {
                tokenRetryTimer.attempts = 0;
                tokenRetryTimer.restart();
            }
            disconnectSource(sourceName);
        }
        function readToken() {
            connectSource("sh -c '# KRONIS_READ_TOKEN ts=" + Date.now() + "\ncat \"${XDG_DATA_HOME:-$HOME/.local/share}/org.dr42.kronis/local_ipc.token\" 2>/dev/null || true'");
        }
        function launchApp() {
            connectSource("sh -c '# KRONIS_LAUNCH_APP ts=" + Date.now() + "\nsystemctl --user start kronis-daemon.service >/dev/null 2>&1 || true; if command -v kronis >/dev/null 2>&1; then nohup kronis >/dev/null 2>&1 & else nohup \"$HOME/.local/bin/kronis\" >/dev/null 2>&1 & fi'");
        }
        function startDaemon() {
            root.daemonBusy = true;
            root.daemonNotice = "Starting daemon...";
            connectSource("sh -c '# KRONIS_START_DAEMON ts=" + Date.now() + "\nif systemctl --user is-active --quiet kronis-daemon.service 2>/dev/null; then true; elif systemctl --user start kronis-daemon.service 2>/dev/null; then true; elif command -v kronis-daemon >/dev/null 2>&1; then nohup kronis-daemon >/dev/null 2>&1 & elif [ -x \"$HOME/.local/bin/kronis-daemon\" ]; then nohup \"$HOME/.local/bin/kronis-daemon\" >/dev/null 2>&1 & fi'");
        }
    }

    Timer {
        id: pollTimer
        interval: 3000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.fetchStatus()
    }

    Timer {
        id: tickTimer
        interval: 1000
        running: true
        repeat: true
        onTriggered: {
            root.updateElapsed();
            if (Math.floor(Date.now() / 1000) % 15 === 0 && typeof arcCanvas !== "undefined") {
                arcCanvas.requestPaint();
            }
        }
    }

    compactRepresentation: MouseArea {
        id: compactRoot
        Layout.minimumWidth: compactRow.implicitWidth + 18
        Layout.preferredWidth: compactRow.implicitWidth + 18
        Layout.minimumHeight: 28
        onClicked: root.expanded = !root.expanded

        Rectangle {
            anchors.fill: parent
            anchors.margins: 2
            radius: 7
            color: "#ee0d1015"
            border.width: 1
            border.color: root.pendingAlert ? "#6c63ff" : "#2e2e38"

            RowLayout {
                id: compactRow
                anchors.centerIn: parent
                spacing: 6

                Rectangle {
                    width: 8
                    height: 8
                    radius: 4
                    color: root.activeBlock ? root.activeBlock.color_hex : "#4b4b60"
                }

                PlasmaComponents.Label {
                    text: root.activeBlock ? root.activeBlock.title : "Kronis"
                    color: "#e2e2ea"
                    font.family: "Azeret Mono"
                    font.pixelSize: 11
                    font.bold: true
                }

                PlasmaComponents.Label {
                    text: root.isOnline ? root.compactTimerText : "OFF"
                    color: root.pendingAlert ? "#a49fff" : "#9494a8"
                    font.family: "Azeret Mono"
                    font.pixelSize: 11
                }
            }
        }
    }

    fullRepresentation: Rectangle {
        id: card
        Layout.minimumWidth: 260
        Layout.minimumHeight: 280
        Layout.preferredWidth: 380
        Layout.preferredHeight: 590

        radius: 12
        color: "#f00d1015"
        border.width: 1
        border.color: root.pendingAlert ? "#6c63ff" : "#2a2a36"

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 14
            spacing: 10

            // Header bar
            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                Image {
                    source: "../icons/kronis.png"
                    Layout.preferredWidth: 20
                    Layout.preferredHeight: 20
                    fillMode: Image.PreserveAspectFit
                    smooth: true
                }

                PlasmaComponents.Label {
                    text: "Kronis"
                    color: "#e2e2ea"
                    font.family: "Instrument Serif"
                    font.italic: true
                    font.pixelSize: 18
                    Layout.fillWidth: true
                }

                Rectangle {
                    radius: 4
                    color: root.isOnline ? "#13291b" : "#22181c"
                    border.width: 1
                    border.color: root.isOnline ? "#22c55e" : "#4b4b60"
                    Layout.preferredHeight: 20
                    Layout.preferredWidth: statusLbl.implicitWidth + 12

                    PlasmaComponents.Label {
                        id: statusLbl
                        anchors.centerIn: parent
                        text: root.isOnline ? "LIVE" : "OFFLINE"
                        color: root.isOnline ? "#4ade80" : "#9494a8"
                        font.family: "Azeret Mono"
                        font.pixelSize: 9
                        font.bold: true
                    }
                }

                PlasmaComponents.ToolButton {
                    icon.name: "view-refresh"
                    onClicked: root.fetchStatus()
                    PlasmaComponents.ToolTip.text: "Refresh"
                    Layout.preferredWidth: 24
                    Layout.preferredHeight: 24
                }
            }

            // Active TimeBlock Hero
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: activeCol.implicitHeight + 18
                radius: 8
                color: "#14161e"
                border.width: 1
                border.color: "#252734"

                Rectangle {
                    width: 4
                    radius: 2
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.margins: 8
                    color: root.activeBlock ? root.activeBlock.color_hex : "#4b4b60"
                }

                ColumnLayout {
                    id: activeCol
                    anchors.fill: parent
                    anchors.leftMargin: 20
                    anchors.rightMargin: 10
                    anchors.topMargin: 9
                    anchors.bottomMargin: 9
                    spacing: 3

                    RowLayout {
                        Layout.fillWidth: true
                        PlasmaComponents.Label {
                            text: root.activeBlock ? root.activeBlock.title : (root.isOnline ? "No active TimeBlock" : "Kronis app not running")
                            color: "#f1f5f9"
                            font.family: "Instrument Serif"
                            font.italic: true
                            font.pixelSize: 19
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        PlasmaComponents.Label {
                            visible: root.activeBlock !== null
                            text: root.activeBlock ? ("since " + root.formatStartClock(root.activeBlock.start_ms)) : ""
                            color: "#7a7a8c"
                            font.family: "Azeret Mono"
                            font.pixelSize: 10
                        }
                    }

                    PlasmaComponents.Label {
                        text: root.elapsedText
                        color: root.activeBlock ? "#e2e2ea" : "#7a7a8c"
                        font.family: "Azeret Mono"
                        font.pixelSize: 20
                        font.bold: true
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        visible: root.isOnline

                        PlasmaComponents.Label {
                            text: "zone: " + root.locationZone +
                                  (root.dailySteps > 0 ? (" · " + root.dailySteps + " steps") : "") +
                                  (root.dailyKcal > 1 ? (" · " + Math.round(root.dailyKcal) + " kcal") : "") +
                                  (root.latestHrBpm ? (" · " + Math.round(root.latestHrBpm) + " bpm") : "") +
                                  (root.latestBatteryPct !== null ? (" · " + Math.round(root.latestBatteryPct) + "%") : "")
                            color: "#7a7a8c"
                            font.family: "Azeret Mono"
                            font.pixelSize: 10
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                    }
                }
            }

            // 24h Circadian Arc Card (full-width semicircle + real Sun/Moon markers)
            Rectangle {
                visible: root.isOnline
                Layout.fillWidth: true
                Layout.preferredHeight: 146
                radius: 8
                color: "#14161e"
                border.width: 1
                border.color: "#252734"

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 9
                    spacing: 2

                    RowLayout {
                        Layout.fillWidth: true
                        PlasmaComponents.Label {
                            text: "24H CIRCADIAN ARC"
                            color: "#7a7a8c"
                            font.family: "Azeret Mono"
                            font.pixelSize: 9
                            font.letterSpacing: 1.0
                            Layout.fillWidth: true
                        }
                        PlasmaComponents.Label {
                            text: "☀ " + root.sunriseLabel + " · ☾ " + root.sunsetLabel
                            color: "#f59e0b"
                            font.family: "Azeret Mono"
                            font.pixelSize: 9
                        }
                    }

                    Canvas {
                        id: arcCanvas
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        renderStrategy: Canvas.Cooperative
                        onWidthChanged: requestPaint()
                        onHeightChanged: requestPaint()
                        onVisibleChanged: if (visible) requestPaint()
                        onAvailableChanged: if (available) requestPaint()
                        onPaint: {
                            var ctx = getContext("2d");
                            ctx.clearRect(0, 0, width, height);
                            if (width <= 20 || height <= 20) return;

                            var cx = width / 2;
                            var cy = height - 12;
                            var r = Math.min(width / 2 - 26, height - 28);
                            if (r < 22) return;

                            // Base obsidian 24h track
                            ctx.beginPath();
                            ctx.arc(cx, cy, r, Math.PI, 2 * Math.PI, false);
                            ctx.strokeStyle = "#262836";
                            ctx.lineWidth = 10;
                            ctx.lineCap = "butt";
                            ctx.stroke();

                            // Contiguous blocks on today's arc
                            var nowSynced = Date.now() + root.clockOffsetMs;
                            var span = root.windowEndMs - root.windowStartMs;
                            if (span > 0 && root.arcBlocks) {
                                for (var i = 0; i < root.arcBlocks.length; i++) {
                                    var b = root.arcBlocks[i];
                                    var rawEnd = b.end_ms ? b.end_ms : nowSynced;
                                    var s = Math.max(b.start_ms, root.windowStartMs);
                                    var e = Math.min(rawEnd, root.windowEndMs);
                                    if (e <= s) continue;
                                    var startAng = Math.PI + ((s - root.windowStartMs) / span) * Math.PI;
                                    var endAng = Math.PI + ((e - root.windowStartMs) / span) * Math.PI;
                                    if (endAng - startAng < 0.015) endAng = startAng + 0.015;
                                    ctx.beginPath();
                                    ctx.arc(cx, cy, r, startAng, endAng, false);
                                    ctx.strokeStyle = b.color_hex || "#6c63ff";
                                    ctx.lineWidth = b.end_ms ? 10 : 12.5;
                                    ctx.stroke();
                                }
                            }

                            // 6-hour ticks
                            var labels = ["00", "06", "12", "18", "24"];
                            ctx.font = "9px monospace";
                            ctx.textAlign = "center";
                            ctx.textBaseline = "middle";
                            for (var t = 0; t <= 4; t++) {
                                var theta = Math.PI + (t / 4) * Math.PI;
                                ctx.beginPath();
                                ctx.arc(cx + (r + 10) * Math.cos(theta), cy + (r + 10) * Math.sin(theta), t % 2 === 0 ? 1.8 : 1.2, 0, 2 * Math.PI);
                                ctx.fillStyle = t % 2 === 0 ? "#e2e2ea" : "#7a7a8c";
                                ctx.fill();

                                var lx = cx + (r + 18) * Math.cos(theta);
                                var ly = cy + (r + 18) * Math.sin(theta);
                                ctx.fillStyle = "#7a7a8c";
                                ctx.fillText(labels[t], lx, ly);
                            }

                            // Crisp Sunrise (Sun with rays) badge on outer ring
                            var sunRiseAng = Math.PI + root.sunriseFrac * Math.PI;
                            var srx = cx + (r + 18) * Math.cos(sunRiseAng);
                            var sry = cy + (r + 18) * Math.sin(sunRiseAng);
                            ctx.beginPath();
                            ctx.arc(srx, sry, 6.5, 0, 2 * Math.PI);
                            ctx.fillStyle = "#14161e";
                            ctx.fill();
                            ctx.strokeStyle = "#3a3d52";
                            ctx.lineWidth = 1;
                            ctx.stroke();
                            ctx.beginPath();
                            ctx.arc(srx, sry, 2.7, 0, 2 * Math.PI);
                            ctx.fillStyle = "#f59e0b";
                            ctx.fill();
                            ctx.strokeStyle = "#f59e0b";
                            ctx.lineWidth = 1;
                            for (var ray = 0; ray < 6; ray++) {
                                var ra = ray * Math.PI / 3;
                                ctx.beginPath();
                                ctx.moveTo(srx + 3.6 * Math.cos(ra), sry + 3.6 * Math.sin(ra));
                                ctx.lineTo(srx + 5.2 * Math.cos(ra), sry + 5.2 * Math.sin(ra));
                                ctx.stroke();
                            }

                            // Crisp Sunset (Moon crescent) badge on outer ring
                            var sunSetAng = Math.PI + root.sunsetFrac * Math.PI;
                            var ssx = cx + (r + 18) * Math.cos(sunSetAng);
                            var ssy = cy + (r + 18) * Math.sin(sunSetAng);
                            ctx.beginPath();
                            ctx.arc(ssx, ssy, 6.5, 0, 2 * Math.PI);
                            ctx.fillStyle = "#14161e";
                            ctx.fill();
                            ctx.strokeStyle = "#3a3d52";
                            ctx.lineWidth = 1;
                            ctx.stroke();
                            ctx.beginPath();
                            ctx.arc(ssx, ssy, 3.3, 0, 2 * Math.PI);
                            ctx.fillStyle = "#fb7185";
                            ctx.fill();
                            ctx.beginPath();
                            ctx.arc(ssx + 1.8, ssy - 1.2, 2.7, 0, 2 * Math.PI);
                            ctx.fillStyle = "#14161e";
                            ctx.fill();

                            // Live NOW pointer
                            if (span > 0 && nowSynced >= root.windowStartMs && nowSynced <= root.windowEndMs) {
                                var nowAng = Math.PI + ((nowSynced - root.windowStartMs) / span) * Math.PI;
                                var ix = cx + (r - 10) * Math.cos(nowAng);
                                var iy = cy + (r - 10) * Math.sin(nowAng);
                                var ox = cx + (r + 9) * Math.cos(nowAng);
                                var oy = cy + (r + 9) * Math.sin(nowAng);
                                ctx.beginPath();
                                ctx.moveTo(ix, iy);
                                ctx.lineTo(ox, oy);
                                ctx.strokeStyle = "#a49fff";
                                ctx.lineWidth = 2.0;
                                ctx.stroke();

                                ctx.beginPath();
                                ctx.arc(ox, oy, 3.0, 0, 2 * Math.PI);
                                ctx.fillStyle = "#c4b5fd";
                                ctx.fill();
                            }

                            // Center label inside arc
                            ctx.fillStyle = "#cbd5e1";
                            ctx.font = "bold 10px monospace";
                            ctx.fillText(root.activeBlock ? root.activeBlock.title : "Idle", cx, cy - 6);
                        }
                    }
                }
            }

            // 7-Day Activity Graph Card (native QML stacked bars + trend overlay)
            Rectangle {
                visible: root.isOnline
                Layout.fillWidth: true
                Layout.preferredHeight: 118
                radius: 8
                color: "#14161e"
                border.width: 1
                border.color: "#252734"

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 9
                    spacing: 4

                    RowLayout {
                        Layout.fillWidth: true
                        PlasmaComponents.Label {
                            text: "7D ACTIVITY GRAPH"
                            color: "#7a7a8c"
                            font.family: "Azeret Mono"
                            font.pixelSize: 9
                            font.letterSpacing: 1.0
                            Layout.fillWidth: true
                        }
                        PlasmaComponents.Label {
                            text: root.totalWeekHoursText()
                            color: "#a49fff"
                            font.family: "Azeret Mono"
                            font.pixelSize: 9
                        }
                    }

                    Item {
                        id: barsHost
                        Layout.fillWidth: true
                        Layout.fillHeight: true

                        Rectangle {
                            anchors.left: parent.left
                            anchors.right: parent.right
                            y: parent.height * 0.28
                            height: 1
                            color: "#1f2230"
                        }
                        Rectangle {
                            anchors.left: parent.left
                            anchors.right: parent.right
                            y: parent.height * 0.56
                            height: 1
                            color: "#1f2230"
                        }

                        Row {
                            anchors.fill: parent
                            anchors.bottomMargin: 13
                            spacing: 6

                            Repeater {
                                model: root.graphDays
                                delegate: Item {
                                    required property var modelData
                                    required property int index
                                    width: (barsHost.width - (Math.max(1, root.graphDays.length) - 1) * 6) / Math.max(1, root.graphDays.length)
                                    height: parent.height

                                    Column {
                                        anchors.bottom: parent.bottom
                                        anchors.horizontalCenter: parent.horizontalCenter
                                        width: Math.min(24, parent.width * 0.72)

                                        Repeater {
                                            model: modelData.segments || []
                                            delegate: Rectangle {
                                                required property var modelData
                                                width: parent.width
                                                height: Math.max(2, (modelData.duration_ms / root.maxWeekDayMs()) * (barsHost.height - 16))
                                                color: modelData.color_hex || "#6c63ff"
                                                radius: 2
                                            }
                                        }
                                    }

                                    PlasmaComponents.Label {
                                        anchors.horizontalCenter: parent.horizontalCenter
                                        anchors.top: parent.bottom
                                        anchors.topMargin: 2
                                        text: (modelData.day_label || "").substring(0, 2)
                                        color: index === root.graphDays.length - 1 ? "#e2e2ea" : "#6b6b80"
                                        font.family: "Azeret Mono"
                                        font.pixelSize: 8
                                    }
                                }
                            }
                        }

                        Canvas {
                            id: graphTrendCanvas
                            anchors.fill: parent
                            anchors.bottomMargin: 13
                            renderStrategy: Canvas.Cooperative
                            onWidthChanged: requestPaint()
                            onHeightChanged: requestPaint()
                            onVisibleChanged: if (visible) requestPaint()
                            onAvailableChanged: if (available) requestPaint()
                            onPaint: {
                                var ctx = getContext("2d");
                                ctx.clearRect(0, 0, width, height);
                                var days = root.graphDays || [];
                                if (width <= 20 || height <= 12 || days.length < 2) return;
                                var maxMs = root.maxWeekDayMs();
                                var colW = (width - (days.length - 1) * 6) / days.length;
                                var pts = [];
                                for (var i = 0; i < days.length; i++) {
                                    var cx = i * (colW + 6) + colW / 2;
                                    var ratio = (days[i].total_ms || 0) / maxMs;
                                    var cy = Math.max(3, height - ratio * (height - 4));
                                    pts.push({ x: cx, y: cy });
                                }
                                ctx.beginPath();
                                ctx.moveTo(pts[0].x, pts[0].y);
                                for (var p = 1; p < pts.length; p++) {
                                    ctx.lineTo(pts[p].x, pts[p].y);
                                }
                                ctx.strokeStyle = "#a49fff";
                                ctx.lineWidth = 1.6;
                                ctx.stroke();
                                for (var q = 0; q < pts.length; q++) {
                                    ctx.beginPath();
                                    ctx.arc(pts[q].x, pts[q].y, 2.2, 0, 2 * Math.PI);
                                    ctx.fillStyle = "#e2e2ea";
                                    ctx.fill();
                                }
                            }
                        }
                    }

                    // Breakdown strip
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        Repeater {
                            model: (root.graphBreakdown || []).slice(0, 4)
                            delegate: RowLayout {
                                required property var modelData
                                spacing: 4
                                Rectangle {
                                    width: 7
                                    height: 7
                                    radius: 3.5
                                    color: modelData.color_hex
                                }
                                PlasmaComponents.Label {
                                    text: modelData.label + " " + root.formatShortHours(modelData.duration_ms)
                                    color: "#9494a8"
                                    font.family: "Azeret Mono"
                                    font.pixelSize: 8
                                }
                            }
                        }
                    }
                }
            }

            // Priority Alert Banner (when inference wants to change block)
            Rectangle {
                visible: root.pendingAlert !== null
                Layout.fillWidth: true
                Layout.preferredHeight: alertCol.implicitHeight + 14
                radius: 8
                color: "#232048"
                border.width: 1
                border.color: "#6c63ff"

                ColumnLayout {
                    id: alertCol
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6

                    PlasmaComponents.Label {
                        Layout.fillWidth: true
                        text: root.pendingAlert
                            ? ("Switch -> " + root.pendingAlert.title + " (" + Math.round(root.pendingAlert.confidence * 100) + "%)")
                            : ""
                        color: "#e2e2ea"
                        font.family: "Azeret Mono"
                        font.pixelSize: 11
                        font.bold: true
                        elide: Text.ElideRight
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        Rectangle {
                            radius: 5
                            color: "#6c63ff"
                            Layout.fillWidth: true
                            Layout.preferredHeight: 26
                            PlasmaComponents.Label {
                                anchors.centerIn: parent
                                text: "Accept"
                                color: "#ffffff"
                                font.family: "Azeret Mono"
                                font.pixelSize: 11
                                font.bold: true
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (root.pendingAlert) {
                                        root.resolveAlert(root.pendingAlert.inference_id, true);
                                    }
                                }
                            }
                        }

                        Rectangle {
                            radius: 5
                            color: "#2c1418"
                            border.width: 1
                            border.color: "#ef4444"
                            Layout.fillWidth: true
                            Layout.preferredHeight: 26
                            PlasmaComponents.Label {
                                anchors.centerIn: parent
                                text: "Wrong"
                                color: "#f87171"
                                font.family: "Azeret Mono"
                                font.pixelSize: 11
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (root.pendingAlert) {
                                        root.resolveAlert(root.pendingAlert.inference_id, false);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Launch controls when daemon isn't running
            RowLayout {
                visible: !root.isOnline
                Layout.fillWidth: true
                spacing: 6

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 32
                    radius: 6
                    color: "#6c63ff"
                    PlasmaComponents.Label {
                        anchors.centerIn: parent
                        text: root.daemonBusy ? "Starting..." : "Start Daemon"
                        color: "#ffffff"
                        font.family: "Azeret Mono"
                        font.pixelSize: 11
                        font.bold: true
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            execLauncher.startDaemon();
                            root.readIpcToken();
                        }
                    }
                }

                Rectangle {
                    Layout.preferredWidth: 88
                    Layout.preferredHeight: 32
                    radius: 6
                    color: "#161822"
                    border.width: 1
                    border.color: "#2a2c3a"
                    PlasmaComponents.Label {
                        anchors.centerIn: parent
                        text: "Open App"
                        color: "#d0d0de"
                        font.family: "Azeret Mono"
                        font.pixelSize: 11
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: execLauncher.launchApp()
                    }
                }
            }

            // 1-Tap Quick Switch Grid
            RowLayout {
                visible: root.isOnline
                Layout.fillWidth: true

                PlasmaComponents.Label {
                    text: "QUICK SWITCH"
                    color: "#6b6b80"
                    font.family: "Azeret Mono"
                    font.pixelSize: 9
                    font.letterSpacing: 1.2
                    Layout.fillWidth: true
                }

                Rectangle {
                    radius: 4
                    color: "#1b1d2a"
                    border.width: 1
                    border.color: "#2e2e40"
                    Layout.preferredHeight: 18
                    Layout.preferredWidth: aiRunLbl.implicitWidth + 10

                    PlasmaComponents.Label {
                        id: aiRunLbl
                        anchors.centerIn: parent
                        text: "Run AI"
                        color: "#a49fff"
                        font.family: "Azeret Mono"
                        font.pixelSize: 9
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.triggerAiPass()
                    }
                }
            }

            GridLayout {
                visible: root.isOnline
                Layout.fillWidth: true
                columns: 2
                columnSpacing: 6
                rowSpacing: 6

                Repeater {
                    model: root.quickLabels
                    delegate: Rectangle {
                        required property var modelData
                        readonly property bool isCurrent: root.activeBlock && root.activeBlock.activity_type === modelData.name
                        Layout.fillWidth: true
                        Layout.preferredHeight: 28
                        radius: 6
                        color: isCurrent ? "#202235" : "#161822"
                        border.width: 1
                        border.color: isCurrent ? modelData.color_hex : "#2a2c3a"

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            spacing: 6

                            Rectangle {
                                width: 8
                                height: 8
                                radius: 4
                                color: modelData.color_hex
                            }

                            PlasmaComponents.Label {
                                text: modelData.label
                                color: isCurrent ? "#ffffff" : "#d0d0de"
                                font.family: "Azeret Mono"
                                font.pixelSize: 10
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.switchBlock(modelData.name)
                        }
                    }
                }
            }

            Item { Layout.fillHeight: true }

            // Footer metadata + notice when offline
            PlasmaComponents.Label {
                visible: !root.isOnline && root.daemonNotice.length > 0
                text: root.daemonNotice
                color: "#a49fff"
                font.family: "Azeret Mono"
                font.pixelSize: 9.5
                Layout.fillWidth: true
                elide: Text.ElideRight
            }

            RowLayout {
                Layout.fillWidth: true
                PlasmaComponents.Label {
                    text: root.priorityDeviceName ? ("priority: " + root.priorityDeviceName) : "kronis :11214"
                    color: "#525268"
                    font.family: "Azeret Mono"
                    font.pixelSize: 9
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                }
                PlasmaComponents.Label {
                    text: root.latestMotion ? root.latestMotion : ""
                    color: "#525268"
                    font.family: "Azeret Mono"
                    font.pixelSize: 9
                }
            }
        }
    }
}
