within BuildingSimulatorReference;
model RadiatorValve "The valve of a radiator, with the pressure that the radiator takes"
  extends Buildings.Fluid.Actuators.Valves.TwoWayEqualPercentage(
    redeclare package Medium = Water,
    CvData = Buildings.Fluid.Types.CvTypes.Kv,
    Kv = TwoRooms.radiatorValveKvs[number],
    m_flow_nominal = HeatingWater.radiatorFlow[number],
    dpFixed_nominal = 1000*TwoRooms.radiatorPressureDrop,
    allowFlowReversal = false,
    strokeTime = 180);
  parameter Integer number "1 in the office, 2 in the corner office";
end RadiatorValve;
