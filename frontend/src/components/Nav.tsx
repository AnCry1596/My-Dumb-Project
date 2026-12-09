import { Link, useLocation, useNavigate } from "react-router-dom";
import { useAuth } from "../context/AuthContext";

export default function Nav() {
  const { user, logout } = useAuth();
  const location = useLocation();
  const navigate = useNavigate();

  if (!user || location.pathname === "/login" || location.pathname === "/signup") {
    return null;
  }

  async function handleSignOut() {
    await logout();
    navigate("/login");
  }

  const linkClass = (path: string) =>
    location.pathname === path
      ? "text-black font-semibold dark:text-zinc-50"
      : "text-zinc-500 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-50";

  return (
    <nav className="flex items-center justify-between border-b border-zinc-200 bg-white px-6 py-3 dark:border-zinc-800 dark:bg-zinc-950">
      <div className="flex items-center gap-5 text-sm">
        <Link to="/" className={linkClass("/")}>
          Logs
        </Link>
        <Link to="/devices" className={linkClass("/devices")}>
          Devices
        </Link>
      </div>
      <div className="flex items-center gap-3 text-sm text-zinc-500 dark:text-zinc-400">
        <span className="truncate max-w-[200px]" title={user.email}>
          {user.name ? `${user.name} (${user.email})` : user.email}
        </span>
        <button
          onClick={handleSignOut}
          className="underline hover:text-black dark:hover:text-zinc-200 cursor-pointer"
        >
          Sign out
        </button>
      </div>
    </nav>
  );
}
