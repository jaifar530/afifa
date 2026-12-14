// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useState, type ReactNode } from "react";
import { Navigate, useLocation, useParams } from "react-router-dom";
import { useMeetDeliveryEnabled } from "../../data/google";
import { useSessionDetail } from "../../data/sessions";
import { joinPath, meetInEffect } from "../../lib/joinLink";
import { LiveSessionLoading } from "./components/LiveSessionEarlyStates";

/**
 * AF-009: a Google Meet session has no audio room. AF-030: Meet in effect (mode
 * Meet with a pasted link) sends people through the series' join link, which
 * records them and opens Meet. Coming from that page the server has just said
 * "Afifa room", so a stale cache must not send her back (no loop).
 */
export function MeetVenueGate({ children }: { children: ReactNode }) {
  const { id } = useParams<{ id: string }>();
  const location = useLocation();
  const detail = useSessionDetail(id, !!id);
  const meetOn = useMeetDeliveryEnabled();
  const fromJoinLink = (location.state as { fromJoinLink?: boolean } | null)?.fromJoinLink === true;
  const sendToJoin = !!id && !!detail.data && !fromJoinLink && meetInEffect(detail.data, meetOn);
  // Review L5: the gate decides on the way in only. Once she is in the room,
  // a refetch (her own switch, a window regaining focus) must not unmount the
  // page before the venue-changed notice; the page moves her itself (the
  // notice, then `venue_is_meet` at the close).
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    if (detail.data && !sendToJoin) setEntered(true);
  }, [detail.data, sendToJoin]);
  if (id && detail.isPending) return <LiveSessionLoading />;
  if (!entered && sendToJoin && detail.data) {
    const code = detail.data.join_code;
    return <Navigate to={code ? joinPath(code) : `/sessions/${id}`} replace />;
  }
  return <>{children}</>;
}
