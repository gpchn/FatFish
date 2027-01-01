import avatarUrl from "../assets/avatar.svg";

export default function FishAvatar({
  size = 32,
  className = "",
}: {
  size?: number;
  className?: string;
}) {
  return (
    <div
      className={`overflow-hidden rounded-full bg-[#122036] ring-1 ring-white/10 ${className}`}
      style={{ width: size, height: size }}
    >
      <img
        src={avatarUrl}
        width={size}
        height={size}
        className="h-full w-full object-cover"
        alt="大肥鱼"
        draggable={false}
      />
    </div>
  );
}
