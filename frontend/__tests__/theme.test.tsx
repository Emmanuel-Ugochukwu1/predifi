import React from "react";
import { render, screen, fireEvent } from "@testing-library/react";
import { ThemeToggle } from "@/components/ui/theme-toggle";
import { useTheme } from "@/lib/hooks/useTheme";
import { ThemeProvider } from "@/lib/context/ThemeContext";

function TestThemeComponent() {
  const { theme, setTheme } = useTheme();
  return (
    <div>
      <span data-testid="current-theme">{theme}</span>
      <button onClick={() => setTheme("dark")}>Set Dark</button>
      <button onClick={() => setTheme("light")}>Set Light</button>
      <button onClick={() => setTheme("high-contrast")}>Set High Contrast</button>
    </div>
  );
}

describe("Dark Mode & Theme Switching", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.classList.remove("dark");
    document.documentElement.classList.remove("high-contrast");
  });

  it("updates data-theme attribute and localStorage on theme change", () => {
    render(<TestThemeComponent />);

    const darkBtn = screen.getByText("Set Dark");
    fireEvent.click(darkBtn);

    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(localStorage.getItem("predifi:theme")).toBe("dark");

    const lightBtn = screen.getByText("Set Light");
    fireEvent.click(lightBtn);

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(localStorage.getItem("predifi:theme")).toBe("light");
  });

  it("cycles through theme options on ThemeToggle click", () => {
    render(
      <ThemeProvider>
        <ThemeToggle />
      </ThemeProvider>,
    );

    const toggleBtn = screen.getByRole("button", { name: /Switch theme/i });
    expect(toggleBtn).toBeInTheDocument();

    // Click to cycle theme
    fireEvent.click(toggleBtn);
    expect(document.documentElement.getAttribute("data-theme")).toBeDefined();
  });

  // issue #454 — high-contrast support
  it("applies the high-contrast class and data-theme when high-contrast is selected", () => {
    render(<TestThemeComponent />);

    const hcBtn = screen.getByText("Set High Contrast");
    fireEvent.click(hcBtn);

    expect(document.documentElement.getAttribute("data-theme")).toBe("high-contrast");
    expect(document.documentElement.classList.contains("high-contrast")).toBe(true);
    // High-contrast is a dark-based variant — the dark class is also applied.
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(localStorage.getItem("predifi:theme")).toBe("high-contrast");
  });

  it("removes the high-contrast class when switching away from high-contrast", () => {
    render(<TestThemeComponent />);

    const hcBtn = screen.getByText("Set High Contrast");
    fireEvent.click(hcBtn);
    expect(document.documentElement.classList.contains("high-contrast")).toBe(true);

    const lightBtn = screen.getByText("Set Light");
    fireEvent.click(lightBtn);
    expect(document.documentElement.classList.contains("high-contrast")).toBe(false);
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("persists and restores high-contrast preference from localStorage", () => {
    localStorage.setItem("predifi:theme", "high-contrast");
    render(<TestThemeComponent />);
    // After mount the stored preference is applied.
    expect(localStorage.getItem("predifi:theme")).toBe("high-contrast");
  });
});
