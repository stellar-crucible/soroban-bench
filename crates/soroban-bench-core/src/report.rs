use crate::ingest::PerStepDiffReport;
use crate::metrics::BenchmarkMetrics;
use crate::scenario::BenchmarkScenario;

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Generator for single-page responsive HTML benchmark and regression diff reports.
pub struct BenchmarkHtmlReporter;

impl BenchmarkHtmlReporter {
    /// Render benchmark results and scenario breakdown as standalone HTML.
    pub fn render(scenario: &BenchmarkScenario, step_metrics: &[BenchmarkMetrics]) -> String {
        let mut rows = String::new();
        let mut labels = String::new();
        let mut cpu_data = String::new();
        let mut mem_data = String::new();

        for (i, step) in scenario.steps.iter().enumerate() {
            let metrics = step_metrics.get(i).cloned().unwrap_or_default();
            rows.push_str(&format!(
                "<tr>\n\
                    <td><strong>{}</strong></td>\n\
                    <td><code>{}</code></td>\n\
                    <td>{}</td>\n\
                    <td>{}</td>\n\
                    <td>{} B</td>\n\
                    <td>{} stroops</td>\n\
                </tr>\n",
                escape_html(&step.name),
                escape_html(&step.contract_method),
                step.iterations,
                metrics.cpu_instructions,
                metrics.memory_bytes,
                metrics.estimated_fee_stroops
            ));

            if i > 0 {
                labels.push_str(", ");
                cpu_data.push_str(", ");
                mem_data.push_str(", ");
            }
            labels.push_str(&format!("'{}'", step.name.replace('\'', "\\'")));
            cpu_data.push_str(&metrics.cpu_instructions.to_string());
            mem_data.push_str(&metrics.memory_bytes.to_string());
        }

        format!(
            "<!DOCTYPE html>\n\
            <html lang=\"en\">\n\
            <head>\n\
            <meta charset=\"UTF-8\">\n\
            <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
            <title>Soroban Bench Report - {name}</title>\n\
            <script src=\"https://cdn.jsdelivr.net/npm/chart.js\"></script>\n\
            <style>\n\
            body {{ font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; margin: 0; padding: 2rem; background: #0f172a; color: #e2e8f0; }}\n\
            .container {{ max-width: 1000px; margin: 0 auto; }}\n\
            header {{ border-bottom: 1px solid #334155; padding-bottom: 1.5rem; margin-bottom: 2rem; }}\n\
            h1 {{ margin: 0 0 0.5rem 0; color: #38bdf8; }}\n\
            .chart-card {{ background: #1e293b; border: 1px solid #334155; border-radius: 8px; padding: 1.5rem; margin-bottom: 2rem; }}\n\
            table {{ width: 100%; border-collapse: collapse; background: #1e293b; border-radius: 8px; overflow: hidden; border: 1px solid #334155; }}\n\
            th, td {{ padding: 0.75rem 1rem; text-align: left; border-bottom: 1px solid #334155; }}\n\
            th {{ background: #0f172a; color: #94a3b8; font-size: 0.85rem; text-transform: uppercase; }}\n\
            code {{ font-family: 'Fira Code', monospace; color: #a5f3fc; }}\n\
            </style>\n\
            </head>\n\
            <body>\n\
            <div class=\"container\">\n\
            <header>\n\
                <h1>Soroban Bench Performance Report</h1>\n\
                <p>Scenario: <strong>{name}</strong> — {desc}</p>\n\
            </header>\n\
            <div class=\"chart-card\">\n\
                <canvas id=\"perfChart\"></canvas>\n\
            </div>\n\
            <table>\n\
                <thead>\n\
                    <tr>\n\
                        <th>Step</th><th>Method</th><th>Iterations</th><th>CPU Instructions</th><th>Memory</th><th>Est. Fee</th>\n\
                    </tr>\n\
                </thead>\n\
                <tbody>\n\
                    {rows}\n\
                </tbody>\n\
            </table>\n\
            </div>\n\
            <script>\n\
            const ctx = document.getElementById('perfChart').getContext('2d');\n\
            new Chart(ctx, {{\n\
                type: 'bar',\n\
                data: {{\n\
                    labels: [{labels}],\n\
                    datasets: [\n\
                        {{ label: 'CPU Instructions', data: [{cpu_data}], backgroundColor: '#38bdf8' }},\n\
                        {{ label: 'Memory (Bytes)', data: [{mem_data}], backgroundColor: '#818cf8' }}\n\
                    ]\n\
                }},\n\
                options: {{\n\
                    responsive: true,\n\
                    plugins: {{ legend: {{ labels: {{ color: '#e2e8f0' }} }} }},\n\
                    scales: {{ x: {{ ticks: {{ color: '#94a3b8' }} }}, y: {{ ticks: {{ color: '#94a3b8' }} }} }}\n\
                }}\n\
            }});\n\
            </script>\n\
            </body>\n\
            </html>",
            name = escape_html(&scenario.name),
            desc = escape_html(&scenario.description),
            rows = rows,
            labels = labels,
            cpu_data = cpu_data,
            mem_data = mem_data
        )
    }

    /// Render a side-by-side Baseline vs Current per-step regression diff dashboard as standalone HTML.
    pub fn render_diff(report: &PerStepDiffReport) -> String {
        let mut rows_html = String::new();
        let mut labels = Vec::new();
        let mut base_cpu = Vec::new();
        let mut curr_cpu = Vec::new();

        for row in &report.rows {
            let b_val = row
                .baseline
                .as_ref()
                .map(|m| m.cpu_instructions)
                .unwrap_or(0);
            let c_val = row
                .current
                .as_ref()
                .map(|m| m.cpu_instructions)
                .unwrap_or(0);
            let b_mem = row.baseline.as_ref().map(|m| m.memory_bytes).unwrap_or(0);
            let c_mem = row.current.as_ref().map(|m| m.memory_bytes).unwrap_or(0);

            let (cpu_pct, mem_pct, badge_color, badge_text) = match &row.diff {
                Some(d) if row.regressed => (
                    format!("{:+.2}%", d.cpu_instructions_pct),
                    format!("{:+.2}%", d.memory_bytes_pct),
                    "#e53e3e",
                    "REGRESSION",
                ),
                Some(d) => (
                    format!("{:+.2}%", d.cpu_instructions_pct),
                    format!("{:+.2}%", d.memory_bytes_pct),
                    "#38a169",
                    "PASS",
                ),
                None if row.baseline.is_none() => {
                    ("new".to_string(), "new".to_string(), "#3182ce", "ADDED")
                }
                None => (
                    "removed".to_string(),
                    "removed".to_string(),
                    "#718096",
                    "REMOVED",
                ),
            };

            rows_html.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td><td>{} B</td><td>{} B</td><td>{}</td><td><span class=\"badge\" style=\"background:{};\">{}</span></td></tr>\n",
                escape_html(&row.name),
                b_val,
                c_val,
                cpu_pct,
                b_mem,
                c_mem,
                mem_pct,
                badge_color,
                badge_text
            ));

            labels.push(format!("'{}'", row.name.replace('\'', "\\'")));
            base_cpu.push(b_val.to_string());
            curr_cpu.push(c_val.to_string());
        }

        let verdict_color = if report.has_regressions {
            "#e53e3e"
        } else {
            "#38a169"
        };
        let verdict_text = if report.has_regressions {
            "REGRESSION DETECTED"
        } else {
            "WITHIN BUDGET"
        };

        format!(
            "<!DOCTYPE html>\n\
            <html lang=\"en\">\n\
            <head>\n\
            <meta charset=\"UTF-8\">\n\
            <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
            <title>Soroban Bench Regression Diff Report</title>\n\
            <script src=\"https://cdn.jsdelivr.net/npm/chart.js\"></script>\n\
            <style>\n\
            body {{ font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; margin: 0; padding: 2rem; background: #0f172a; color: #e2e8f0; }}\n\
            .container {{ max-width: 1100px; margin: 0 auto; }}\n\
            header {{ border-bottom: 1px solid #334155; padding-bottom: 1.5rem; margin-bottom: 2rem; display: flex; justify-content: space-between; align-items: center; }}\n\
            h1 {{ margin: 0; color: #38bdf8; }}\n\
            .badge {{ color: #fff; padding: 0.25rem 0.65rem; border-radius: 4px; font-size: 0.8rem; font-weight: bold; }}\n\
            .chart-card {{ background: #1e293b; border: 1px solid #334155; border-radius: 8px; padding: 1.5rem; margin-bottom: 2rem; }}\n\
            table {{ width: 100%; border-collapse: collapse; background: #1e293b; border-radius: 8px; overflow: hidden; border: 1px solid #334155; }}\n\
            th, td {{ padding: 0.75rem 0.9rem; text-align: left; border-bottom: 1px solid #334155; }}\n\
            th {{ background: #0f172a; color: #94a3b8; font-size: 0.8rem; text-transform: uppercase; }}\n\
            code {{ font-family: 'Fira Code', monospace; color: #a5f3fc; }}\n\
            </style>\n\
            </head>\n\
            <body>\n\
            <div class=\"container\">\n\
            <header>\n\
                <div><h1>Soroban Bench Gas Regression Diff</h1><p>Threshold: {:.1}% | Aggregate CPU Δ: {:+.2}% | Aggregate Mem Δ: {:+.2}%</p></div>\n\
                <span class=\"badge\" style=\"background:{verdict_color};\">{verdict_text}</span>\n\
            </header>\n\
            <div class=\"chart-card\"><canvas id=\"diffChart\"></canvas></div>\n\
            <table>\n\
                <thead><tr><th>Step / Case</th><th>Base CPU</th><th>Current CPU</th><th>CPU Δ%</th><th>Base Mem</th><th>Current Mem</th><th>Mem Δ%</th><th>Status</th></tr></thead>\n\
                <tbody>{rows_html}</tbody>\n\
            </table>\n\
            </div>\n\
            <script>\n\
            const ctx = document.getElementById('diffChart').getContext('2d');\n\
            new Chart(ctx, {{\n\
                type: 'bar',\n\
                data: {{\n\
                    labels: [{labels}],\n\
                    datasets: [\n\
                        {{ label: 'Baseline CPU', data: [{base_cpu}], backgroundColor: '#64748b' }},\n\
                        {{ label: 'Current CPU', data: [{curr_cpu}], backgroundColor: '#38bdf8' }}\n\
                    ]\n\
                }},\n\
                options: {{ responsive: true, plugins: {{ legend: {{ labels: {{ color: '#e2e8f0' }} }} }}, scales: {{ x: {{ ticks: {{ color: '#94a3b8' }} }}, y: {{ ticks: {{ color: '#94a3b8' }} }} }} }}\n\
            }});\n\
            </script>\n\
            </body>\n\
            </html>",
            report.threshold_pct,
            report.aggregate_diff.cpu_instructions_pct,
            report.aggregate_diff.memory_bytes_pct,
            labels = labels.join(", "),
            base_cpu = base_cpu.join(", "),
            curr_cpu = curr_cpu.join(", ")
        )
    }
}
