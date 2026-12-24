within BuildingSimulatorReference;
package HeatingWater "How much water the parts of buildings/two-rooms are built for, and what it takes to move it"
  constant Modelica.Units.SI.SpecificHeatCapacity cp = 4184;

  constant Modelica.Units.SI.MassFlowRate substationFlow =
    1000*TwoRooms.heatingPower/cp/(TwoRooms.buildingWaterOut - TwoRooms.buildingWaterIn);
  constant Modelica.Units.SI.MassFlowRate districtFlow =
    1000*TwoRooms.heatingPower/cp/(TwoRooms.districtWaterIn - TwoRooms.districtWaterOut);
  constant Modelica.Units.SI.MassFlowRate radiatorFlow[2] =
    {1000*TwoRooms.radiatorPower[i]/cp/(TwoRooms.radiatorWaterIn - TwoRooms.radiatorWaterOut) for i in 1:2};

  function flowAt "Through an open valve"
    input Real kvs(unit = "m3/h") "Flow of the open valve at 1 bar";
    input Modelica.Units.SI.PressureDifference dp;
    output Modelica.Units.SI.MassFlowRate m_flow;
  algorithm
    m_flow := kvs*Water.d_const/3600*sqrt(dp/100000);
  end flowAt;

  function pressureAt "Over an open valve"
    input Real kvs(unit = "m3/h") "Flow of the open valve at 1 bar";
    input Modelica.Units.SI.MassFlowRate m_flow;
    output Modelica.Units.SI.PressureDifference dp;
  algorithm
    dp := 100000*(m_flow*3600/Water.d_const/kvs)^2;
  end pressureAt;
end HeatingWater;
