import logoUrl from "../assets/logo.svg";
import logoSmallUrl from "../assets/logo-small.svg";

/** The 9AIHub mark: a nine-spoke web on a dark tile. `large` uses the
 *  detailed artwork; the default is the simplified variant drawn for small sizes. */
export function Logo({ className, large = false }: { className?: string; large?: boolean }) {
  return (
    <img
      src={large ? logoUrl : logoSmallUrl}
      alt=""
      aria-hidden
      draggable={false}
      className={className}
    />
  );
}
